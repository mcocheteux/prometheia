use crate::icons::icon;
use gpui::{Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px, rgb};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Light,
    Dark,
    Sepia,
}
#[derive(Clone, Copy)]
pub struct Theme {
    pub ink: u32,
    pub muted: u32,
    pub surface: u32,
    pub canvas: u32,
    pub sidebar: u32,
    pub line: u32,
    pub accent: u32,
    pub strong: u32,
    pub tint: u32,
    pub hover: u32,
    pub inset: u32,
    pub stage: u32,
    pub warm: u32,
    pub warm_ink: u32,
    pub danger: u32,
}
impl Appearance {
    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Sepia => "Sepia",
        }
    }
    pub fn theme(self) -> Theme {
        match self {
            Self::Light => Theme {
                ink: 0x141622,
                muted: 0x555d70,
                surface: 0xffffff,
                canvas: 0xf7f8fb,
                sidebar: 0xf4f5f9,
                line: 0xe6e9f1,
                accent: 0x2448df,
                strong: 0x1d38b4,
                tint: 0xeaf0ff,
                hover: 0xf1f3f8,
                inset: 0xf0f2f7,
                stage: 0xeef0f5,
                warm: 0xfff3da,
                warm_ink: 0x655234,
                danger: 0x983333,
            },
            Self::Dark => Theme {
                ink: 0xeef0f7,
                muted: 0xa7afc4,
                surface: 0x191c27,
                canvas: 0x141722,
                sidebar: 0x141722,
                line: 0x303548,
                accent: 0x4262d7,
                strong: 0xa6b8ff,
                tint: 0x252f50,
                hover: 0x242939,
                inset: 0x232736,
                stage: 0x0f121b,
                warm: 0x3a2e24,
                warm_ink: 0xedcba2,
                danger: 0xffb2b5,
            },
            Self::Sepia => Theme {
                ink: 0x33261b,
                muted: 0x6b5744,
                surface: 0xfffaf0,
                canvas: 0xf7efdf,
                sidebar: 0xf4e9d6,
                line: 0xe6d6bd,
                accent: 0x945015,
                strong: 0x79400f,
                tint: 0xf5e6ca,
                hover: 0xefe0c8,
                inset: 0xf1e5d1,
                stage: 0xf0e2cc,
                warm: 0xf5e4c5,
                warm_ink: 0x6d4c2b,
                danger: 0x983333,
            },
        }
    }
}

pub fn text(label: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(label.into())
}
pub fn heading(label: impl Into<SharedString>, size: f32, theme: Theme) -> Div {
    text(label, size, theme.ink).font_weight(FontWeight::SEMIBOLD)
}
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    glyph: Option<&str>,
    theme: Theme,
    primary: bool,
) -> Stateful<Div> {
    let color = if primary { 0xffffff } else { theme.ink };
    div()
        .id(id)
        .h(px(36.))
        .px_3()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded(px(9.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(color))
        .when(primary, |node| {
            node.bg(rgb(theme.accent))
                .hover(move |el| el.bg(rgb(theme.strong)))
        })
        .when(!primary, |node| {
            node.border_1()
                .border_color(rgb(theme.line))
                .hover(move |el| el.bg(rgb(theme.hover)))
        })
        .children(glyph.map(|name| icon(name, color)))
        .child(label.into())
}
pub fn quiet_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    glyph: Option<&str>,
    theme: Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.))
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(7.))
        .cursor_pointer()
        .text_size(px(13.))
        .text_color(rgb(theme.muted))
        .hover(move |el| el.bg(rgb(theme.hover)).text_color(rgb(theme.ink)))
        .children(glyph.map(|name| icon(name, theme.muted)))
        .child(label.into())
}
pub fn rule(theme: Theme) -> Div {
    div().w_full().h(px(1.)).bg(rgb(theme.line))
}
