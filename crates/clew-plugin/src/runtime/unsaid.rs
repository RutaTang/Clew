//! What a plugin's types are with nothing said in them, so that what is
//! made of one here says only what it is about.

use super::*;

/// Each `kind`, with the fields listed as given and the rest empty.
macro_rules! unsaid {
    ($($kind:ident { $($field:ident: $value:expr),* $(,)? })*) => {
        $(
            impl Default for $kind {
                fn default() -> Self {
                    $kind { $($field: $value),* }
                }
            }
        )*
    };
}

unsaid! {
    Action { command: String::new(), input: None, ask: None, only_shows: false }
    Item {
        title: String::new(),
        icon: None,
        detail: None,
        at: None,
        tag: None,
        tag_icon: None,
        level: None,
        action: None,
        link: None,
        words: String::new(),
        ink: None,
    }
    Row { cells: Vec::new(), at: None, action: None, link: None }
    Table { columns: Vec::new(), rows: Vec::new(), sorted: None }
    Fact { name: String::new(), value: String::new(), ink: None }
    Figure {
        value: String::new(),
        change: String::new(),
        note: String::new(),
        ink: None,
        trend: Vec::new(),
        base: None,
        above: Ink::Accent,
        below: Ink::Accent,
        bars: Vec::new(),
        facts: Vec::new(),
    }
    Series {
        name: String::new(),
        shape: Shape::Line,
        ink: Ink::Accent,
        values: Vec::new(),
        joined: false,
        falling: Ink::Quiet,
        inks: Vec::new(),
        opens: Vec::new(),
        highs: Vec::new(),
        bases: Vec::new(),
        lows: Vec::new(),
    }
    Pane {
        share: 1,
        series: Vec::new(),
        rules: Vec::new(),
        decimals: 2,
        unit: String::new(),
    }
    Plot {
        labels: Vec::new(),
        panes: Vec::new(),
        marks: Vec::new(),
        spans: Vec::new(),
        span: 0,
        tall: 0,
    }
    Profile {
        steps: Vec::new(),
        now: 0.0,
        above: Ink::Red,
        below: Ink::Green,
        decimals: 2,
        facts: Vec::new(),
    }
    Tiles {
        groups: Vec::new(),
        tiles: Vec::new(),
        full: 1.0,
        above: Ink::Red,
        below: Ink::Green,
        unit: String::new(),
        tall: 0,
    }
    Panel {
        title: String::new(),
        note: String::new(),
        search: String::new(),
        choices: Vec::new(),
        tools: Vec::new(),
        blocks: Vec::new(),
        share: 0,
        action: None,
    }
    PanelColumn { share: 1, least: 240, panels: Vec::new() }
    PanelRow { tall: 0, columns: Vec::new() }
    Board { choices: Vec::new(), tools: Vec::new(), rows: Vec::new() }
    View { title: String::new(), note: String::new(), blocks: Vec::new(), board: None }
}
