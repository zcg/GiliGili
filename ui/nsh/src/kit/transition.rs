use super::{UiContext, sheet::SheetPresentation};
use nsh_core::{LayoutAnimation, LayoutCurve, LayoutTransition, prelude::*};

fn spec(axis: MotionChannel, offset: f32, opacity: f32, ms: f32) -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(ms).easing(Easing::Bezier(0.2, 0., 0., 1.)))
        .values(MotionChannel::Opacity, [opacity, 1.])
        .values(axis, [offset, 0.])
}

fn horizontal(x: f32, opacity: f32, ms: f32) -> MotionSpec {
    spec(MotionChannel::TranslateX, x, opacity, ms)
}

pub(crate) fn panel(ctx: Memo<UiContext>) -> View {
    sheet(ctx, ctx.get_untracked().into())
}

pub(crate) fn sheet(ctx: Memo<UiContext>, presentation: SheetPresentation) -> View {
    if ctx.get_untracked().is_tv() || untracked(reduce_motion) {
        return view();
    }
    if presentation == SheetPresentation::BottomSheet {
        let rise = spec(MotionChannel::TranslateY, 18., 0.68, 155.);
        view().bind_motion(&motion().entering(rise))
    } else {
        overlay()
    }
}

pub(crate) fn dialog(ctx: Memo<UiContext>) -> impl FnOnce(View) -> View {
    move |v| {
        if ctx.get_untracked().is_tv() || untracked(reduce_motion) {
            return v;
        }
        v.bind_motion(&motion().entering(spec(MotionChannel::TranslateY, 6., 0.56, 135.)))
    }
}

pub(crate) fn overlay() -> View {
    if untracked(reduce_motion) {
        return view();
    }
    if try_os() != Some(nsh_core::platform::Os::Android) {
        cleanup(move || {
            if !reduce_motion() {
                animate_layout(LayoutAnimation {
                    delete: Some(LayoutTransition::new(LayoutCurve::EaseOut, 110.)),
                    ..Default::default()
                });
            }
        });
    }
    view().bind_motion(&motion().entering(horizontal(10., 0.45, 145.)))
}

pub(crate) fn page(ctx: Memo<UiContext>) -> View {
    navigate(ctx, false)
}

pub(crate) fn navigate(ctx: Memo<UiContext>, back: bool) -> View {
    let policy = ctx.get_untracked();
    if policy.is_tv() || untracked(reduce_motion) {
        return view();
    }
    let enter = if back {
        horizontal(-12., 0.8, 145.)
    } else {
        horizontal(if policy.is_phone() { 22. } else { 14. }, 0.74, 180.)
    };
    view().bind_motion(&motion().entering(enter))
}

pub(crate) fn ordered<T: Ord>(old: &T, new: &T) -> f32 {
    match new.cmp(old) {
        std::cmp::Ordering::Less => -12.,
        std::cmp::Ordering::Equal => 0.,
        std::cmp::Ordering::Greater => 12.,
    }
}

pub(crate) fn changes<V: Element, T: PartialEq + 'static>(
    ctx: Memo<UiContext>,
    key: impl Fn() -> T + 'static,
    direction: impl Fn(&T, &T) -> f32 + 'static,
) -> impl FnOnce(V) -> V {
    on_change(ctx, key, move |old, new| Some(direction(old, new)))
}

pub(crate) fn reveal<V: Element>(
    ctx: Memo<UiContext>,
    page: impl Fn() -> bool + 'static,
    modal: impl Fn() -> bool + 'static,
) -> impl FnOnce(V) -> V {
    on_change(
        ctx,
        move || (page(), modal()),
        |old, new| match new {
            (false, false) if old.0 => Some(-12.),
            (false, false) => Some(0.),
            _ => None,
        },
    )
}

fn on_change<V: Element, T: PartialEq + 'static>(
    ctx: Memo<UiContext>,
    key: impl Fn() -> T + 'static,
    direction: impl Fn(&T, &T) -> Option<f32> + 'static,
) -> impl FnOnce(V) -> V {
    move |v| {
        if ctx.get_untracked().is_tv() {
            return v;
        }
        let transition = motion();
        let previous = stored(untracked(&key));
        effect(move || {
            let next = key();
            let old = previous.replace(next);
            previous.with(|current| {
                if current != &old
                    && let Some(x) = untracked(|| direction(&old, current))
                {
                    let ms = if x == 0. {
                        120.
                    } else if x < 0. {
                        140.
                    } else {
                        155.
                    };
                    let _ = transition.play(horizontal(x, 0.76, ms));
                }
            });
        });
        v.bind_motion(&transition)
    }
}
