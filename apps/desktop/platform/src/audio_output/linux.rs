use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::PathBuf,
    ptr,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use async_channel::{Sender, TrySendError};
use gpui_kit::{App, Task};
use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};

const AUTO_NULL_SINK: &str = "auto_null";
const DEBOUNCE: Duration = Duration::from_millis(40);
const PA_CHANNELS_MAX: usize = 32;

const PA_CONTEXT_READY: c_int = 4;
const PA_CONTEXT_FAILED: c_int = 5;
const PA_CONTEXT_TERMINATED: c_int = 6;
const PA_CONTEXT_NOAUTOSPAWN: u32 = 0x1;

const PA_SUBSCRIPTION_MASK_SINK: u32 = 0x1;
const PA_SUBSCRIPTION_MASK_SERVER: u32 = 0x80;

const PA_SUBSCRIPTION_EVENT_FACILITY_MASK: u32 = 0xf;
const PA_SUBSCRIPTION_EVENT_SINK: u32 = 0x0;
const PA_SUBSCRIPTION_EVENT_SERVER: u32 = 0x7;

const PA_PORT_AVAILABLE_NO: c_int = 1;
const PA_PORT_AVAILABLE_YES: c_int = 2;

#[repr(C)]
struct PaMainloop {
    _private: [u8; 0],
}

#[repr(C)]
struct PaMainloopApi {
    _private: [u8; 0],
}

#[repr(C)]
struct PaContext {
    _private: [u8; 0],
}

#[repr(C)]
struct PaOperation {
    _private: [u8; 0],
}

#[repr(C)]
struct PaSampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct PaChannelMap {
    channels: u8,
    map: [c_int; PA_CHANNELS_MAX],
}

#[repr(C)]
struct PaCVolume {
    channels: u8,
    values: [u32; PA_CHANNELS_MAX],
}

#[repr(C)]
struct PaSinkPortInfo {
    name: *const c_char,
    description: *const c_char,
    priority: u32,
    available: c_int,
}

#[repr(C)]
struct PaSinkInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
    sample_spec: PaSampleSpec,
    channel_map: PaChannelMap,
    owner_module: u32,
    volume: PaCVolume,
    mute: c_int,
    monitor_source: u32,
    monitor_source_name: *const c_char,
    latency: u64,
    driver: *const c_char,
    flags: c_int,
    proplist: *mut c_void,
    configured_latency: u64,
    base_volume: u32,
    state: c_int,
    n_volume_steps: u32,
    card: u32,
    n_ports: u32,
    ports: *const *const PaSinkPortInfo,
    active_port: *const PaSinkPortInfo,
}

#[repr(C)]
struct PaServerInfo {
    user_name: *const c_char,
    host_name: *const c_char,
    server_version: *const c_char,
    server_name: *const c_char,
    sample_spec: PaSampleSpec,
    default_sink_name: *const c_char,
}

type PaContextNotifyCb = unsafe extern "C" fn(*mut PaContext, *mut c_void);
type PaContextSuccessCb = unsafe extern "C" fn(*mut PaContext, c_int, *mut c_void);
type PaContextSubscribeCb = unsafe extern "C" fn(*mut PaContext, u32, u32, *mut c_void);
type PaServerInfoCb = unsafe extern "C" fn(*mut PaContext, *const PaServerInfo, *mut c_void);
type PaSinkInfoCb = unsafe extern "C" fn(*mut PaContext, *const PaSinkInfo, c_int, *mut c_void);

struct PulseApi {
    _library: Library,
    mainloop_new: unsafe extern "C" fn() -> *mut PaMainloop,
    mainloop_free: unsafe extern "C" fn(*mut PaMainloop),
    mainloop_get_api: unsafe extern "C" fn(*mut PaMainloop) -> *mut PaMainloopApi,
    mainloop_prepare: unsafe extern "C" fn(*mut PaMainloop, c_int) -> c_int,
    mainloop_poll: unsafe extern "C" fn(*mut PaMainloop) -> c_int,
    mainloop_dispatch: unsafe extern "C" fn(*mut PaMainloop) -> c_int,
    mainloop_wakeup: unsafe extern "C" fn(*mut PaMainloop),
    context_new: unsafe extern "C" fn(*mut PaMainloopApi, *const c_char) -> *mut PaContext,
    context_unref: unsafe extern "C" fn(*mut PaContext),
    context_set_state_callback:
        unsafe extern "C" fn(*mut PaContext, Option<PaContextNotifyCb>, *mut c_void),
    context_get_state: unsafe extern "C" fn(*const PaContext) -> c_int,
    context_connect: unsafe extern "C" fn(*mut PaContext, *const c_char, u32, *const c_void) -> c_int,
    context_disconnect: unsafe extern "C" fn(*mut PaContext),
    context_set_subscribe_callback:
        unsafe extern "C" fn(*mut PaContext, Option<PaContextSubscribeCb>, *mut c_void),
    context_subscribe: unsafe extern "C" fn(
        *mut PaContext,
        u32,
        Option<PaContextSuccessCb>,
        *mut c_void,
    ) -> *mut PaOperation,
    context_get_server_info:
        unsafe extern "C" fn(*mut PaContext, Option<PaServerInfoCb>, *mut c_void) -> *mut PaOperation,
    context_get_sink_info_list:
        unsafe extern "C" fn(*mut PaContext, Option<PaSinkInfoCb>, *mut c_void) -> *mut PaOperation,
    operation_cancel: unsafe extern "C" fn(*mut PaOperation),
    operation_unref: unsafe extern "C" fn(*mut PaOperation),
}

unsafe impl Send for PulseApi {}
unsafe impl Sync for PulseApi {}

impl PulseApi {
    fn load() -> Result<&'static Self, &'static str> {
        static API: OnceLock<Result<PulseApi, String>> = OnceLock::new();
        API.get_or_init(Self::open).as_ref().map_err(String::as_str)
    }

    fn open() -> Result<Self, String> {
        let library = open_library()?;
        unsafe {
            let symbol = |name: &[u8]| -> Result<*mut c_void, String> {
                library
                    .get::<*mut c_void>(name)
                    .map(|sym| *sym)
                    .map_err(|error| format!("加载 PulseAudio 符号失败：{error}"))
            };
            macro_rules! load_fn {
                ($name:literal, $ty:ty) => {
                    std::mem::transmute::<*mut c_void, $ty>(symbol($name)?)
                };
            }
            Ok(Self {
                mainloop_new: load_fn!(b"pa_mainloop_new\0", unsafe extern "C" fn() -> *mut PaMainloop),
                mainloop_free: load_fn!(b"pa_mainloop_free\0", unsafe extern "C" fn(*mut PaMainloop)),
                mainloop_get_api: load_fn!(
                    b"pa_mainloop_get_api\0",
                    unsafe extern "C" fn(*mut PaMainloop) -> *mut PaMainloopApi
                ),
                mainloop_prepare: load_fn!(
                    b"pa_mainloop_prepare\0",
                    unsafe extern "C" fn(*mut PaMainloop, c_int) -> c_int
                ),
                mainloop_poll: load_fn!(
                    b"pa_mainloop_poll\0",
                    unsafe extern "C" fn(*mut PaMainloop) -> c_int
                ),
                mainloop_dispatch: load_fn!(
                    b"pa_mainloop_dispatch\0",
                    unsafe extern "C" fn(*mut PaMainloop) -> c_int
                ),
                mainloop_wakeup: load_fn!(
                    b"pa_mainloop_wakeup\0",
                    unsafe extern "C" fn(*mut PaMainloop)
                ),
                context_new: load_fn!(
                    b"pa_context_new\0",
                    unsafe extern "C" fn(*mut PaMainloopApi, *const c_char) -> *mut PaContext
                ),
                context_unref: load_fn!(b"pa_context_unref\0", unsafe extern "C" fn(*mut PaContext)),
                context_set_state_callback: load_fn!(
                    b"pa_context_set_state_callback\0",
                    unsafe extern "C" fn(*mut PaContext, Option<PaContextNotifyCb>, *mut c_void)
                ),
                context_get_state: load_fn!(
                    b"pa_context_get_state\0",
                    unsafe extern "C" fn(*const PaContext) -> c_int
                ),
                context_connect: load_fn!(
                    b"pa_context_connect\0",
                    unsafe extern "C" fn(*mut PaContext, *const c_char, u32, *const c_void) -> c_int
                ),
                context_disconnect: load_fn!(
                    b"pa_context_disconnect\0",
                    unsafe extern "C" fn(*mut PaContext)
                ),
                context_set_subscribe_callback: load_fn!(
                    b"pa_context_set_subscribe_callback\0",
                    unsafe extern "C" fn(*mut PaContext, Option<PaContextSubscribeCb>, *mut c_void)
                ),
                context_subscribe: load_fn!(
                    b"pa_context_subscribe\0",
                    unsafe extern "C" fn(
                        *mut PaContext,
                        u32,
                        Option<PaContextSuccessCb>,
                        *mut c_void,
                    ) -> *mut PaOperation
                ),
                context_get_server_info: load_fn!(
                    b"pa_context_get_server_info\0",
                    unsafe extern "C" fn(
                        *mut PaContext,
                        Option<PaServerInfoCb>,
                        *mut c_void,
                    ) -> *mut PaOperation
                ),
                context_get_sink_info_list: load_fn!(
                    b"pa_context_get_sink_info_list\0",
                    unsafe extern "C" fn(
                        *mut PaContext,
                        Option<PaSinkInfoCb>,
                        *mut c_void,
                    ) -> *mut PaOperation
                ),
                operation_cancel: load_fn!(
                    b"pa_operation_cancel\0",
                    unsafe extern "C" fn(*mut PaOperation)
                ),
                operation_unref: load_fn!(
                    b"pa_operation_unref\0",
                    unsafe extern "C" fn(*mut PaOperation)
                ),
                _library: library,
            })
        }
    }
}

fn open_library() -> Result<Library, String> {
    const LIBRARY: &str = "libpulse.so.0";
    if let Ok(exe) = std::env::current_exe()
        && let Some(directory) = exe.parent()
        && let Some(app) = std::env::var_os("APPDIR").map(PathBuf::from)
        && app.is_absolute()
        && directory == app.join("usr/bin")
    {
        let bundled = app.join("usr/lib").join(LIBRARY);
        if bundled.is_file()
            && let Ok(library) = unsafe { Library::open(Some(&bundled), RTLD_NOW | RTLD_LOCAL) }
        {
            return Ok(library);
        }
    }
    unsafe { Library::open(Some(LIBRARY), RTLD_NOW | RTLD_LOCAL) }
        .map_err(|error| format!("无法加载 {LIBRARY}：{error}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PortAvailability {
    Unknown,
    No,
    Yes,
}

impl PortAvailability {
    fn from_raw(value: c_int) -> Self {
        match value {
            PA_PORT_AVAILABLE_NO => Self::No,
            PA_PORT_AVAILABLE_YES => Self::Yes,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Port {
    name: String,
    available: PortAvailability,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Sink {
    name: String,
    ports: Vec<Port>,
    active_port: Option<Port>,
}

impl Sink {
    fn port(&self, name: &str) -> Option<&Port> {
        self.ports.iter().find(|port| port.name == name)
    }

    fn port_unavailable(&self, previous: &Port) -> bool {
        if previous.available == PortAvailability::No {
            return false;
        }
        match self.port(&previous.name) {
            Some(current) => current.available == PortAvailability::No,
            None => {
                self.active_port
                    .as_ref()
                    .is_none_or(|active| active.name != previous.name)
                    && !self.ports.is_empty()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Output {
    sink_name: String,
    active_port: Option<Port>,
}

impl Output {
    fn from_snapshot(default_sink: Option<&str>, sinks: &[Sink]) -> Option<Self> {
        let name = default_sink.filter(|name| !name.is_empty() && *name != AUTO_NULL_SINK)?;
        let sink = sinks.iter().find(|sink| sink.name == name)?;
        Some(Self {
            sink_name: sink.name.clone(),
            active_port: sink.active_port.clone(),
        })
    }

    fn disconnected(&self, next: Option<&Self>, sinks: &[Sink]) -> bool {
        if let Some(next) = next
            && next.sink_name == self.sink_name
        {
            let Some(previous_port) = &self.active_port else {
                return false;
            };
            return sinks
                .iter()
                .find(|sink| sink.name == next.sink_name)
                .is_some_and(|sink| sink.port_unavailable(previous_port));
        }
        let Some(previous_sink) = sinks.iter().find(|sink| sink.name == self.sink_name) else {
            return true;
        };
        self.active_port
            .as_ref()
            .is_some_and(|port| previous_sink.port_unavailable(port))
    }
}

#[derive(Default)]
struct Tracker {
    baseline: bool,
    current: Option<Output>,
}

impl Tracker {
    fn update(&mut self, default_sink: Option<&str>, sinks: &[Sink]) -> bool {
        let next = Output::from_snapshot(default_sink, sinks);
        if !self.baseline {
            self.current = next;
            self.baseline = true;
            return false;
        }
        let lost = self
            .current
            .as_ref()
            .is_some_and(|previous| previous.disconnected(next.as_ref(), sinks));
        if next.is_some() || lost {
            self.current = next;
        }
        lost
    }
}

#[derive(Clone, Copy)]
struct MainloopPtr(*mut PaMainloop);

unsafe impl Send for MainloopPtr {}

struct Shutdown {
    requested: AtomicBool,
    mainloop: Mutex<Option<MainloopPtr>>,
}

impl Shutdown {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            requested: AtomicBool::new(false),
            mainloop: Mutex::new(None),
        })
    }

    fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }

    fn set_mainloop(&self, mainloop: Option<*mut PaMainloop>) {
        if let Ok(mut guard) = self.mainloop.lock() {
            *guard = mainloop.map(MainloopPtr);
        }
    }

    fn signal(&self, api: &PulseApi) {
        self.requested.store(true, Ordering::Release);
        if let Ok(guard) = self.mainloop.lock()
            && let Some(mainloop) = *guard
        {
            unsafe { (api.mainloop_wakeup)(mainloop.0) };
        }
    }
}

struct Stop {
    api: &'static PulseApi,
    shutdown: Arc<Shutdown>,
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.shutdown.signal(self.api);
    }
}

struct PendingSnapshot {
    default_sink: Option<String>,
    server_done: bool,
    sinks: Vec<Sink>,
    sinks_done: bool,
    failed: bool,
    server_op: *mut PaOperation,
    sinks_op: *mut PaOperation,
}

impl PendingSnapshot {
    fn new() -> Self {
        Self {
            default_sink: None,
            server_done: false,
            sinks: Vec::new(),
            sinks_done: false,
            failed: false,
            server_op: ptr::null_mut(),
            sinks_op: ptr::null_mut(),
        }
    }

    fn cancel(&mut self, api: &PulseApi) {
        cancel_op(api, &mut self.server_op);
        cancel_op(api, &mut self.sinks_op);
    }
}

struct WatcherState {
    api: &'static PulseApi,
    disconnected: Sender<()>,
    tracker: Tracker,
    ready: bool,
    terminated: bool,
    failed_before_ready: bool,
    dirty_since: Option<Instant>,
    subscribe_op: *mut PaOperation,
    pending: Option<PendingSnapshot>,
}

impl WatcherState {
    fn new(api: &'static PulseApi, disconnected: Sender<()>) -> Self {
        Self {
            api,
            disconnected,
            tracker: Tracker::default(),
            ready: false,
            terminated: false,
            failed_before_ready: false,
            dirty_since: None,
            subscribe_op: ptr::null_mut(),
            pending: None,
        }
    }

    fn cancel_operations(&mut self) {
        cancel_op(self.api, &mut self.subscribe_op);
        if let Some(pending) = &mut self.pending {
            pending.cancel(self.api);
        }
        self.pending = None;
    }

    fn start_snapshot(&mut self, context: *mut PaContext) {
        if self.pending.is_some() || !self.ready || self.terminated {
            return;
        }
        self.dirty_since = None;
        let state_ptr = ptr::from_mut(self).cast::<c_void>();
        self.pending = Some(PendingSnapshot::new());
        let server_op =
            unsafe { (self.api.context_get_server_info)(context, Some(on_server_info), state_ptr) };
        if server_op.is_null() {
            self.pending = None;
            return;
        }
        if let Some(pending) = &mut self.pending {
            pending.server_op = server_op;
        } else {
            unsafe { (self.api.operation_unref)(server_op) };
            return;
        }
        let sinks_op =
            unsafe { (self.api.context_get_sink_info_list)(context, Some(on_sink_info), state_ptr) };
        if sinks_op.is_null() {
            if let Some(pending) = &mut self.pending {
                pending.cancel(self.api);
            }
            self.pending = None;
            return;
        }
        if let Some(pending) = &mut self.pending {
            pending.sinks_op = sinks_op;
        } else {
            unsafe { (self.api.operation_unref)(sinks_op) };
        }
    }

    fn finish_snapshot_if_ready(&mut self) {
        let ready = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.server_done && pending.sinks_done);
        if !ready {
            return;
        }
        let Some(mut pending) = self.pending.take() else {
            return;
        };
        unref_op(self.api, &mut pending.server_op);
        unref_op(self.api, &mut pending.sinks_op);
        if !pending.failed
            && self.tracker.update(pending.default_sink.as_deref(), &pending.sinks)
            && matches!(self.disconnected.try_send(()), Err(TrySendError::Closed(())))
        {
            self.terminated = true;
        }
    }
}

fn unref_op(api: &PulseApi, op: &mut *mut PaOperation) {
    let current = std::mem::replace(op, ptr::null_mut());
    if !current.is_null() {
        unsafe { (api.operation_unref)(current) };
    }
}

fn cancel_op(api: &PulseApi, op: &mut *mut PaOperation) {
    let current = std::mem::replace(op, ptr::null_mut());
    if !current.is_null() {
        unsafe {
            (api.operation_cancel)(current);
            (api.operation_unref)(current);
        }
    }
}

unsafe fn read_cstr(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned())
}

unsafe fn read_port(ptr: *const PaSinkPortInfo) -> Option<Port> {
    if ptr.is_null() {
        return None;
    }
    let info = unsafe { &*ptr };
    let name = unsafe { read_cstr(info.name) }?;
    Some(Port {
        name,
        available: PortAvailability::from_raw(info.available),
    })
}

unsafe extern "C" fn on_context_state(context: *mut PaContext, userdata: *mut c_void) {
    if userdata.is_null() {
        return;
    }
    let state = unsafe { &mut *userdata.cast::<WatcherState>() };
    match unsafe { (state.api.context_get_state)(context) } {
        PA_CONTEXT_READY => {
            state.ready = true;
            let op = unsafe {
                (state.api.context_subscribe)(
                    context,
                    PA_SUBSCRIPTION_MASK_SINK | PA_SUBSCRIPTION_MASK_SERVER,
                    Some(on_subscribe_complete),
                    userdata,
                )
            };
            if op.is_null() {
                state.failed_before_ready = true;
                state.terminated = true;
                return;
            }
            state.subscribe_op = op;
            state.start_snapshot(context);
        }
        PA_CONTEXT_FAILED | PA_CONTEXT_TERMINATED => {
            if !state.ready {
                state.failed_before_ready = true;
            }
            state.terminated = true;
        }
        _ => {}
    }
}

unsafe extern "C" fn on_subscribe_complete(
    _context: *mut PaContext,
    success: c_int,
    userdata: *mut c_void,
) {
    if userdata.is_null() {
        return;
    }
    let state = unsafe { &mut *userdata.cast::<WatcherState>() };
    unref_op(state.api, &mut state.subscribe_op);
    if success == 0 {
        state.failed_before_ready = !state.tracker.baseline;
        state.terminated = true;
    }
}

unsafe extern "C" fn on_subscribe_event(
    _context: *mut PaContext,
    event_type: u32,
    _index: u32,
    userdata: *mut c_void,
) {
    if userdata.is_null() {
        return;
    }
    let facility = event_type & PA_SUBSCRIPTION_EVENT_FACILITY_MASK;
    if facility != PA_SUBSCRIPTION_EVENT_SINK && facility != PA_SUBSCRIPTION_EVENT_SERVER {
        return;
    }
    let state = unsafe { &mut *userdata.cast::<WatcherState>() };
    state.dirty_since.get_or_insert_with(Instant::now);
}

unsafe extern "C" fn on_server_info(
    _context: *mut PaContext,
    info: *const PaServerInfo,
    userdata: *mut c_void,
) {
    if userdata.is_null() {
        return;
    }
    let state = unsafe { &mut *userdata.cast::<WatcherState>() };
    if let Some(pending) = &mut state.pending {
        if info.is_null() {
            pending.failed = true;
        } else {
            pending.default_sink = unsafe { read_cstr((*info).default_sink_name) };
        }
        pending.server_done = true;
    }
    state.finish_snapshot_if_ready();
}

unsafe extern "C" fn on_sink_info(
    _context: *mut PaContext,
    info: *const PaSinkInfo,
    eol: c_int,
    userdata: *mut c_void,
) {
    if userdata.is_null() {
        return;
    }
    let state = unsafe { &mut *userdata.cast::<WatcherState>() };
    if let Some(pending) = &mut state.pending {
        if eol < 0 {
            pending.failed = true;
            pending.sinks_done = true;
        } else if eol > 0 {
            pending.sinks_done = true;
        } else if !info.is_null() {
            let sink = unsafe { &*info };
            if let Some(name) = unsafe { read_cstr(sink.name) } {
                let mut ports = Vec::new();
                if !sink.ports.is_null() && sink.n_ports > 0 {
                    for index in 0..sink.n_ports as usize {
                        let port_ptr = unsafe { *sink.ports.add(index) };
                        if port_ptr.is_null() {
                            break;
                        }
                        if let Some(port) = unsafe { read_port(port_ptr) } {
                            ports.push(port);
                        }
                    }
                }
                let active_port = unsafe { read_port(sink.active_port) };
                pending.sinks.push(Sink { name, ports, active_port });
            }
        }
    }
    if eol != 0 {
        state.finish_snapshot_if_ready();
    }
}

fn run_loop(
    api: &'static PulseApi,
    shutdown: Arc<Shutdown>,
    disconnected: Sender<()>,
    server: Option<CString>,
) -> Result<(), String> {
    let mainloop = unsafe { (api.mainloop_new)() };
    if mainloop.is_null() {
        return Err("无法创建 PulseAudio 主循环。".into());
    }
    shutdown.set_mainloop(Some(mainloop));

    let result = run_with_mainloop(api, mainloop, &shutdown, disconnected, server.as_deref());

    shutdown.set_mainloop(None);
    unsafe { (api.mainloop_free)(mainloop) };
    result
}

fn run_with_mainloop(
    api: &'static PulseApi,
    mainloop: *mut PaMainloop,
    shutdown: &Shutdown,
    disconnected: Sender<()>,
    server: Option<&CStr>,
) -> Result<(), String> {
    let mainloop_api = unsafe { (api.mainloop_get_api)(mainloop) };
    if mainloop_api.is_null() {
        return Err("无法获取 PulseAudio 主循环接口。".into());
    }
    let context = unsafe { (api.context_new)(mainloop_api, c"GiliGili".as_ptr()) };
    if context.is_null() {
        return Err("无法创建 PulseAudio 上下文。".into());
    }

    let mut state = Box::new(WatcherState::new(api, disconnected));
    let state_ptr = ptr::from_mut(state.as_mut()).cast::<c_void>();

    unsafe {
        (api.context_set_state_callback)(context, Some(on_context_state), state_ptr);
        (api.context_set_subscribe_callback)(context, Some(on_subscribe_event), state_ptr);
    }

    let server_ptr = server.map_or(ptr::null(), CStr::as_ptr);
    let connected =
        unsafe { (api.context_connect)(context, server_ptr, PA_CONTEXT_NOAUTOSPAWN, ptr::null()) };
    let result = if connected < 0 {
        Err("无法连接 PulseAudio / PipeWire 音频服务。".into())
    } else {
        while !shutdown.is_requested() && !state.terminated {
            if state.ready
                && state.pending.is_none()
                && let Some(dirty_since) = state.dirty_since
                && dirty_since.elapsed() >= DEBOUNCE
            {
                state.start_snapshot(context);
            }
            let timeout = if state.ready && state.pending.is_none() {
                state.dirty_since.map_or(-1, |dirty_since| {
                    let remaining = DEBOUNCE.saturating_sub(dirty_since.elapsed());
                    c_int::try_from(remaining.as_micros()).unwrap_or(c_int::MAX)
                })
            } else {
                -1
            };
            if unsafe { (api.mainloop_prepare)(mainloop, timeout) } < 0 {
                break;
            }
            if shutdown.is_requested() {
                break;
            }
            if unsafe { (api.mainloop_poll)(mainloop) } < 0 {
                break;
            }
            if shutdown.is_requested() {
                break;
            }
            if unsafe { (api.mainloop_dispatch)(mainloop) } < 0 {
                break;
            }
        }
        if state.failed_before_ready && !shutdown.is_requested() {
            Err("PulseAudio / PipeWire 音频服务连接失败。".into())
        } else {
            Ok(())
        }
    };

    unsafe {
        (api.context_set_state_callback)(context, None, ptr::null_mut());
        (api.context_set_subscribe_callback)(context, None, ptr::null_mut());
    }
    state.cancel_operations();
    unsafe {
        (api.context_disconnect)(context);
        (api.context_unref)(context);
    }
    result
}

fn spawn_watcher(
    disconnected: Sender<()>,
    server: Option<CString>,
) -> Option<(Stop, thread::JoinHandle<()>)> {
    let api = match PulseApi::load() {
        Ok(api) => api,
        Err(error) => {
            eprintln!("无法监听 Linux 音频输出设备变更：{error}");
            return None;
        }
    };
    let shutdown = Shutdown::new();
    let worker_shutdown = shutdown.clone();
    let spawned = thread::Builder::new().name("audio-output".into()).spawn(move || {
        if let Err(error) = run_loop(api, worker_shutdown, disconnected, server) {
            eprintln!("无法监听 Linux 音频输出设备变更：{error}");
        }
    });
    match spawned {
        Ok(handle) => Some((Stop { api, shutdown }, handle)),
        Err(error) => {
            eprintln!("无法启动 Linux 音频输出监听线程：{error}");
            None
        }
    }
}

pub(super) fn watch(cx: &App, disconnected: impl Fn() + 'static) -> Task<()> {
    cx.spawn(async move |_| {
        let (send, events) = async_channel::bounded(1);
        let Some((_stop, _handle)) = spawn_watcher(send, None) else {
            return;
        };
        while events.recv().await.is_ok() {
            disconnected();
        }
    })
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of, size_of};

    use super::*;

    fn port(name: &str, available: PortAvailability) -> Port {
        Port { name: name.into(), available }
    }

    fn sink(name: &str, ports: Vec<Port>, active: Option<Port>) -> Sink {
        Sink { name: name.into(), ports, active_port: active }
    }

    #[test]
    fn pulse_abi_layouts_match_libpulse_headers() {
        assert_eq!(size_of::<PaSampleSpec>(), 12);
        assert_eq!(align_of::<PaSampleSpec>(), 4);
        assert_eq!(offset_of!(PaSampleSpec, format), 0);
        assert_eq!(offset_of!(PaSampleSpec, rate), 4);
        assert_eq!(offset_of!(PaSampleSpec, channels), 8);

        assert_eq!(size_of::<PaChannelMap>(), 132);
        assert_eq!(offset_of!(PaChannelMap, map), 4);

        assert_eq!(size_of::<PaCVolume>(), 132);
        assert_eq!(offset_of!(PaCVolume, values), 4);

        assert_eq!(offset_of!(PaSinkPortInfo, name), 0);
        assert_eq!(offset_of!(PaSinkPortInfo, priority), 16);
        assert_eq!(offset_of!(PaSinkPortInfo, available), 20);

        assert_eq!(offset_of!(PaSinkInfo, name), 0);
        assert_eq!(offset_of!(PaSinkInfo, sample_spec), 24);
        assert_eq!(offset_of!(PaSinkInfo, channel_map), 36);
        assert_eq!(offset_of!(PaSinkInfo, volume), 172);
        assert_eq!(offset_of!(PaSinkInfo, n_ports), 376);
        assert_eq!(offset_of!(PaSinkInfo, ports), 384);
        assert_eq!(offset_of!(PaSinkInfo, active_port), 392);

        assert_eq!(offset_of!(PaServerInfo, sample_spec), 32);
        assert_eq!(offset_of!(PaServerInfo, default_sink_name), 48);
    }

    #[test]
    fn unplugging_active_sink_triggers_disconnect_even_when_falling_back() {
        let mut tracker = Tracker::default();
        let speaker = sink("pci.speaker", vec![], None);
        let usb = sink(
            "usb.headset",
            vec![port("analog-output", PortAvailability::Unknown)],
            Some(port("analog-output", PortAvailability::Unknown)),
        );

        assert!(!tracker.update(Some("usb.headset"), &[speaker.clone(), usb]));
        assert!(tracker.update(Some("pci.speaker"), std::slice::from_ref(&speaker)));
        assert!(!tracker.update(Some("pci.speaker"), &[speaker]));
    }

    #[test]
    fn unplugging_last_sink_to_auto_null_triggers_disconnect_and_plugging_back_does_not() {
        let mut tracker = Tracker::default();
        let usb = sink("usb.headset", vec![], None);
        let auto_null = sink(AUTO_NULL_SINK, vec![], None);

        assert!(!tracker.update(Some("usb.headset"), std::slice::from_ref(&usb)));
        assert!(tracker.update(Some(AUTO_NULL_SINK), std::slice::from_ref(&auto_null)));
        assert!(!tracker.update(Some("usb.headset"), &[usb]));
        assert!(!tracker.update(Some(AUTO_NULL_SINK), &[auto_null, sink("usb.headset", vec![], None)],));
    }

    #[test]
    fn manual_switch_and_plugging_in_new_device_do_not_trigger_disconnect() {
        let mut tracker = Tracker::default();
        let speaker = sink("pci.speaker", vec![], None);
        let bluetooth = sink("bluez.headphones", vec![], None);

        assert!(!tracker.update(Some("pci.speaker"), std::slice::from_ref(&speaker)));
        assert!(!tracker.update(Some("bluez.headphones"), &[speaker.clone(), bluetooth.clone()]));
        assert!(!tracker.update(Some("pci.speaker"), &[speaker, bluetooth]));
    }

    #[test]
    fn unplugging_analog_headphones_on_same_sink_triggers_disconnect() {
        let mut tracker = Tracker::default();
        let hp_yes = port("analog-output-headphones", PortAvailability::Yes);
        let hp_no = port("analog-output-headphones", PortAvailability::No);
        let line_no = port("analog-output-lineout", PortAvailability::No);
        let line_yes = port("analog-output-lineout", PortAvailability::Yes);

        let initial = sink("pci.analog", vec![line_no.clone(), hp_yes.clone()], Some(hp_yes.clone()));
        assert!(!tracker.update(Some("pci.analog"), &[initial]));

        let manual_port_switch =
            sink("pci.analog", vec![line_yes.clone(), hp_yes.clone()], Some(line_yes.clone()));
        assert!(!tracker.update(Some("pci.analog"), &[manual_port_switch]));

        let back_to_hp = sink("pci.analog", vec![line_yes.clone(), hp_yes.clone()], Some(hp_yes));
        assert!(!tracker.update(Some("pci.analog"), &[back_to_hp]));

        let unplugged = sink("pci.analog", vec![line_yes.clone(), hp_no], Some(line_yes));
        assert!(tracker.update(Some("pci.analog"), &[unplugged]));
    }

    #[test]
    fn unplugging_analog_headphones_while_switching_sink_triggers_disconnect() {
        let mut tracker = Tracker::default();
        let hp_yes = port("analog-output-headphones", PortAvailability::Yes);
        let hp_no = port("analog-output-headphones", PortAvailability::No);
        let hdmi = sink(
            "pci.hdmi",
            vec![port("hdmi-output-0", PortAvailability::Yes)],
            Some(port("hdmi-output-0", PortAvailability::Yes)),
        );

        let initial = sink("pci.analog", vec![hp_yes.clone()], Some(hp_yes));
        assert!(!tracker.update(Some("pci.analog"), &[initial, hdmi.clone()]));

        let after_unplug = sink("pci.analog", vec![hp_no], None);
        assert!(tracker.update(Some("pci.hdmi"), &[after_unplug, hdmi]));
    }

    #[test]
    fn transient_empty_default_sink_preserves_tracking_when_sink_is_still_alive() {
        let mut tracker = Tracker::default();
        let usb = sink("usb.headset", vec![], None);

        assert!(!tracker.update(Some("usb.headset"), std::slice::from_ref(&usb)));
        assert!(!tracker.update(None, std::slice::from_ref(&usb)));
        assert!(tracker.update(None, &[]));
    }

    #[test]
    fn unreachable_pulse_server_exits_cleanly_without_disconnect_event() {
        let (send, events) = async_channel::bounded(1);
        let server = CString::new("unix:/nonexistent-giligili-pulse-test/native").ok();
        if let Some((stop, handle)) = spawn_watcher(send, server) {
            assert!(handle.join().is_ok());
            drop(stop);
            assert!(events.try_recv().is_err());
        }
    }

    #[test]
    #[ignore]
    fn live_pulse_server_distinguishes_manual_switch_from_sink_removal() {
        use std::process::Command;

        fn pactl(args: &[&str]) -> Option<String> {
            let output = Command::new("pactl").args(args).output().ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        }

        struct Cleanup {
            original_default: Option<String>,
            modules: Vec<String>,
        }

        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Some(default) = &self.original_default {
                    let _ = pactl(&["set-default-sink", default]);
                }
                for module in self.modules.drain(..).rev() {
                    let _ = pactl(&["unload-module", &module]);
                }
            }
        }

        let original_default = pactl(&["get-default-sink"]);
        let Some(mod_a) = pactl(&["load-module", "module-null-sink", "sink_name=giligili_test_a"])
        else {
            return;
        };
        let Some(mod_b) = pactl(&["load-module", "module-null-sink", "sink_name=giligili_test_b"])
        else {
            let _ = pactl(&["unload-module", &mod_a]);
            return;
        };
        let mut cleanup = Cleanup {
            original_default,
            modules: vec![mod_a, mod_b.clone()],
        };

        assert!(pactl(&["set-default-sink", "giligili_test_a"]).is_some());
        thread::sleep(Duration::from_millis(100));

        let (send, events) = async_channel::bounded(1);
        let Some((stop, handle)) = spawn_watcher(send, None) else {
            return;
        };
        thread::sleep(Duration::from_millis(150));

        assert!(pactl(&["set-default-sink", "giligili_test_b"]).is_some());
        thread::sleep(Duration::from_millis(250));
        assert!(events.try_recv().is_err());

        assert!(pactl(&["unload-module", &mod_b]).is_some());
        cleanup.modules.pop();
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut received = false;
        while Instant::now() < deadline {
            if events.try_recv().is_ok() {
                received = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(received);

        drop(stop);
        assert!(handle.join().is_ok());
    }

    #[test]
    #[ignore]
    fn live_pipewire_server_distinguishes_manual_switch_from_sink_removal() {
        use std::process::Command;

        fn run(bin: &str, args: &[&str]) -> Option<String> {
            let output = Command::new(bin).args(args).output().ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
        }

        fn find_node(label: &str) -> Option<String> {
            let status = run("wpctl", &["status"])?;
            status.lines().find_map(|line| {
                if !line.contains(label) {
                    return None;
                }
                line.split_whitespace().find_map(|token| {
                    let id = token.strip_suffix('.')?;
                    (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
                        .then(|| id.to_owned())
                })
            })
        }

        fn create_sink(name: &str, label: &str) -> Option<String> {
            let props = format!(
                "{{ factory.name=support.null-audio-sink node.name={name} node.description={label} media.class=Audio/Sink object.linger=true }}"
            );
            run("pw-cli", &["create-node", "adapter", &props])?;
            for _ in 0..25 {
                if let Some(id) = find_node(label) {
                    return Some(id);
                }
                thread::sleep(Duration::from_millis(40));
            }
            None
        }

        fn wait_disconnect(events: &async_channel::Receiver<()>) -> bool {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if events.try_recv().is_ok() {
                    return true;
                }
                thread::sleep(Duration::from_millis(20));
            }
            false
        }

        struct Cleanup(Vec<String>);

        impl Drop for Cleanup {
            fn drop(&mut self) {
                for id in self.0.drain(..).rev() {
                    let _ = run("pw-cli", &["destroy", &id]);
                }
            }
        }

        let Some(id_a) = create_sink("giligili_pw_a", "GiliGiliTestA") else {
            return;
        };
        let Some(id_b) = create_sink("giligili_pw_b", "GiliGiliTestB") else {
            let _ = run("pw-cli", &["destroy", &id_a]);
            return;
        };
        let mut cleanup = Cleanup(vec![id_a.clone(), id_b.clone()]);

        assert!(run("wpctl", &["set-default", &id_a]).is_some());
        thread::sleep(Duration::from_millis(150));

        let (send, events) = async_channel::bounded(1);
        let Some((stop, handle)) = spawn_watcher(send, None) else {
            return;
        };
        thread::sleep(Duration::from_millis(200));

        assert!(run("wpctl", &["set-default", &id_b]).is_some());
        thread::sleep(Duration::from_millis(300));
        assert!(events.try_recv().is_err());

        assert!(run("pw-cli", &["destroy", &id_b]).is_some());
        cleanup.0.pop();
        assert!(wait_disconnect(&events));

        thread::sleep(Duration::from_millis(200));
        assert!(run("pw-cli", &["destroy", &id_a]).is_some());
        cleanup.0.pop();
        assert!(wait_disconnect(&events));

        let Some(id_c) = create_sink("giligili_pw_c", "GiliGiliTestC") else {
            drop(stop);
            assert!(handle.join().is_ok());
            return;
        };
        cleanup.0.push(id_c.clone());
        assert!(run("wpctl", &["set-default", &id_c]).is_some());
        thread::sleep(Duration::from_millis(300));
        assert!(events.try_recv().is_err());

        assert!(run("pw-cli", &["destroy", &id_c]).is_some());
        cleanup.0.pop();
        assert!(wait_disconnect(&events));

        drop(stop);
        assert!(handle.join().is_ok());
    }
}
