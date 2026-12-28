use super::UiContext;
use nsh_core::{LayoutAnimation, LayoutCurve, LayoutTransition, prelude::*};

fn spec(x: f32, opacity: f32, ms: f32) -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(ms).easing(Easing::EaseOut))
        .values(MotionChannel::Opacity, [opacity, 1.])
        .values(MotionChannel::TranslateX, [x, 0.])
}

pub(crate) fn panel(ctx: Memo<UiContext>) -> View {
    if ctx.get_untracked().is_phone() && !untracked(reduce_motion) {
        let rise = MotionSpec::new(KeyframeTiming::new(175.).easing(Easing::EaseOut))
            .values(MotionChannel::Opacity, [0.65, 1.])
            .values(MotionChannel::TranslateY, [22., 0.]);
        return view().bind_motion(&motion().entering(rise));
    }
    if ctx.get_untracked().is_tablet() {
        overlay()
    } else {
        view()
    }
}

pub(crate) fn overlay() -> View {
    if untracked(reduce_motion) {
        return view();
    }
    cleanup(move || {
        if !reduce_motion() {
            animate_layout(LayoutAnimation {
                delete: Some(LayoutTransition::new(LayoutCurve::EaseOut, 160.)),
                ..Default::default()
            });
        }
    });
    view().bind_motion(&motion().entering(spec(8., 0., 180.)))
}

pub(crate) fn page(ctx: Memo<UiContext>) -> View {
    let policy = ctx.get_untracked();
    if policy.is_tv() || untracked(reduce_motion) {
        return view();
    }
    let enter = if policy.is_phone() {
        spec(26., 0.75, 210.)
    } else {
        spec(14., 0.55, 200.)
    };
    view().bind_motion(&motion().entering(enter))
}

pub(crate) fn changes<V: Element, T: PartialEq + 'static>(
    ctx: Memo<UiContext>,
    key: impl Fn() -> T + 'static,
    direction: impl Fn(&T, &T) -> f32 + 'static,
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
                if current != &old {
                    let x = direction(&old, current);
                    let _ = transition.play(spec(x, 0.62, if x == 0. { 160. } else { 190. }));
                }
            });
        });
        v.bind_motion(&transition)
    }
}
