//! The light in the assistant's island while it listens and thinks.
use crate::surface::Cx;
use smooth_compose::gfx::Layer;
use smooth_compose::glass::{ease, span};
use smooth_compose::painter::Painter;
use smooth_core::color::{rgb, Color};
use smooth_core::Rect;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;

/// Blue whatever the accent is: it says the same thing everywhere.
pub const BLUE: Color = rgb(0x2F7BFF);

pub struct Glow {
    at: Rect,
    light: Layer,
}

/// Brightest in the middle, and still blue at the edge.
pub fn paint(p: &Painter) {
    let a = p.area();
    p.fill(a, a.h / 2.0, BLUE.alpha(0.55));
    let (most, rings) = (a.w.min(a.h) / 2.0, 14);
    for i in 1..=rings {
        p.circle(a.cx(), a.cy(), most * i as f32 / rings as f32, BLUE.alpha(0.12));
    }
}

/// Breathe behind what is in `root`, or stop.
pub fn show(glow: &mut Option<Glow>, cx: &Cx, root: &ContainerVisual, at: Option<Rect>) -> Result<()> {
    if glow.as_ref().map(|g| g.at) == at && glow.as_ref().is_none_or(|g| !g.light.stale()) {
        return Ok(());
    }
    if let Some(g) = glow.take() {
        root.Children()?.Remove(&g.light.visual)?;
    }
    let Some(at) = at else { return Ok(()) };
    let light = cx.gfx.layer()?;
    light.paint(at.w, at.h, cx.scale, |p| paint(p))?;
    root.Children()?.InsertAtBottom(&light.visual)?;
    if !cx.motion.reduced {
        let (c, soft) = (&cx.gfx.compositor, ease(&cx.gfx.compositor)?);
        let a = c.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.0, 0.5), (0.5, 1.0), (1.0, 0.5)] {
            a.InsertKeyFrameWithEasingFunction(t, v, &soft)?;
        }
        a.SetDuration(span(Duration::from_millis(1600)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        light.visual.StartAnimation(h!("Opacity"), &a)?;
    }
    *glow = Some(Glow { at, light });
    Ok(())
}
