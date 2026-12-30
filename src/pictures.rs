//! Pictures in a note: image files, formulas and diagrams.
use crate::themes::Colors;
use crate::look::Look;
use gpui::*;
use smallvec::SmallVec;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
pub struct Picture {
    pub image: Arc<RenderImage>,
    pub size: Size<Pixels>,
}

/// What to draw. It also serves as the cache key.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    File(std::path::PathBuf),
    Math { tex: String, color: [u8; 3], size: u32 },
    Diagram { code: String, theme: &'static Colors },
}

/// Runs off the main thread.
pub fn draw(source: &Source, scale: f32, svg: &SvgRenderer) -> anyhow::Result<Picture> {
    match source {
        Source::File(path) => file(path, scale, svg),
        Source::Math { tex, color, size } => vector(&math(tex, *color, *size as f64)?, scale, svg),
        Source::Diagram { code, theme } => vector(&diagram(code, theme)?, scale, svg),
    }
}

fn file(path: &Path, scale: f32, svg: &SvgRenderer) -> anyhow::Result<Picture> {
    let bytes = std::fs::read(path)?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        return vector(&String::from_utf8_lossy(&bytes), scale, svg);
    }
    let mut picture = image::load_from_memory(&bytes)?;
    let natural = (picture.width(), picture.height());
    // Large photos are kept at the size a window can show.
    let limit = (1600. * scale) as u32;
    if natural.0 > limit || natural.1 > limit {
        picture = picture.resize(limit, limit, image::imageops::FilterType::Triangle);
    }
    let mut pixels = picture.into_rgba8();
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
    }
    let frame = image::Frame::new(pixels);
    Ok(Picture {
        image: Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))),
        size: size(px(natural.0 as f32), px(natural.1 as f32)),
    })
}

fn vector(code: &str, scale: f32, svg: &SvgRenderer) -> anyhow::Result<Picture> {
    let image = svg.render_single_frame(code.as_bytes(), scale)?;
    let real = image.size(0);
    // The renderer draws at twice the scale, for smooth edges.
    let by = scale * 2.;
    Ok(Picture { image, size: size(px(real.width.0 as f32 / by), px(real.height.0 as f32 / by)) })
}

fn math(tex: &str, color: [u8; 3], size: f64) -> anyhow::Result<String> {
    let nodes = ratex_parser::parse(tex).map_err(|e| anyhow::anyhow!("{e}"))?;
    let color = ratex_types::color::Color::rgb(color[0] as f32 / 255., color[1] as f32 / 255., color[2] as f32 / 255.);
    let options = ratex_layout::LayoutOptions { color, ..Default::default() };
    let list = ratex_layout::to_display_list(&ratex_layout::layout(&nodes, &options));
    let options = ratex_svg::SvgOptions { font_size: size, padding: 4., embed_glyphs: true, ..Default::default() };
    Ok(ratex_svg::render_to_svg(&list, &options))
}

fn diagram(code: &str, theme: &Colors) -> anyhow::Result<String> {
    use mermaid_rs_renderer as mermaid;
    let mut options = mermaid::RenderOptions::default();
    let t = &mut options.theme;
    let [back, box_, line, text] = [theme.back, theme.panel, theme.muted, theme.text].map(|c| format!("#{c:06x}"));
    let [back, box_, line, text] = [&back, &box_, &line, &text];
    for (slot, value) in [
        (&mut t.background, back),
        (&mut t.primary_color, box_),
        (&mut t.secondary_color, box_),
        (&mut t.tertiary_color, back),
        (&mut t.primary_text_color, text),
        (&mut t.text_color, text),
        (&mut t.primary_border_color, line),
        (&mut t.line_color, line),
        (&mut t.edge_label_background, back),
        (&mut t.cluster_background, back),
        (&mut t.cluster_border, line),
        (&mut t.sequence_actor_fill, box_),
        (&mut t.sequence_actor_border, line),
        (&mut t.sequence_actor_line, line),
        (&mut t.sequence_note_fill, box_),
        (&mut t.sequence_note_border, line),
        (&mut t.sequence_activation_fill, box_),
        (&mut t.sequence_activation_border, line),
        (&mut t.pie_title_text_color, text),
        (&mut t.pie_section_text_color, text),
        (&mut t.pie_legend_text_color, text),
    ] {
        *slot = value.to_string();
    }
    mermaid::render_with_options(code, options)
}

pub fn math_source(tex: &str, look: &Look) -> Source {
    let c = look.text.to_rgb();
    let color = [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8);
    Source::Math { tex: tex.trim().to_string(), color, size: (look.size * 1.25).round() as u32 }
}
