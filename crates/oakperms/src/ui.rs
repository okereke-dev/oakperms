use oakperms_core::{AuditSeverity, GroupLayer, ResolutionOutcome};
use pumpkin_plugin_api::{common::RgbColor, text::TextComponent};

// ---- OakPerms Design Palette ---------------------------------------------------------------

pub const OAK_GREEN: RgbColor = RgbColor {
    r: 0x7F,
    g: 0xB3,
    b: 0x6A,
};
pub const OAK_GOLD: RgbColor = RgbColor {
    r: 0xF2,
    g: 0xC1,
    b: 0x4E,
};
pub const CREAM: RgbColor = RgbColor {
    r: 0xE8,
    g: 0xE2,
    b: 0xD0,
};
pub const MUTED: RgbColor = RgbColor {
    r: 0x9E,
    g: 0xA3,
    b: 0xA8,
};
pub const WHITE: RgbColor = RgbColor {
    r: 0xFF,
    g: 0xFF,
    b: 0xFF,
};
pub const SUCCESS: RgbColor = RgbColor {
    r: 0x6E,
    g: 0xE7,
    b: 0x87,
};
pub const ERROR: RgbColor = RgbColor {
    r: 0xF2,
    g: 0x6D,
    b: 0x6D,
};
pub const WARN: RgbColor = RgbColor {
    r: 0xF3,
    g: 0xC9,
    b: 0x3F,
};
pub const INFO: RgbColor = RgbColor {
    r: 0x64,
    g: 0xE5,
    b: 0xDF,
};
pub const UTILITY: RgbColor = RgbColor {
    r: 0xC0,
    g: 0x84,
    b: 0xFC,
};

pub fn text(s: &str, color: RgbColor) -> TextComponent {
    TextComponent::text(s).color_rgb(color).bold(false)
}

pub fn bold(s: &str, color: RgbColor) -> TextComponent {
    TextComponent::text(s).color_rgb(color).bold(true)
}

/// Standard brand prefix: `OakPerms › `
pub fn prefix() -> TextComponent {
    TextComponent::text("")
        .add_child(bold("OakPerms", OAK_GREEN))
        .add_child(text(" › ", MUTED))
}

/// Branded success message: `OakPerms › <msg>`
pub fn ok(msg: &str) -> TextComponent {
    prefix().add_child(text(msg, CREAM))
}

/// Branded accent success with highlighted target: `OakPerms › <lead> <highlight><tail>`
pub fn ok_kv(lead: &str, highlight: &str, tail: &str) -> TextComponent {
    prefix()
        .add_child(text(lead, CREAM))
        .add_child(bold(highlight, OAK_GOLD))
        .add_child(text(tail, CREAM))
}

/// Branded error message for CommandError.
pub fn err(msg: &str) -> TextComponent {
    prefix()
        .add_child(bold("✖ ", ERROR))
        .add_child(text(msg, ERROR))
}

/// Section header with subtle divider: `OakPerms › <title>`
pub fn header(title: &str) -> TextComponent {
    prefix().add_child(bold(title, OAK_GOLD))
}

pub fn layer_color(layer: GroupLayer) -> RgbColor {
    match layer {
        GroupLayer::Progression => OAK_GREEN,
        GroupLayer::Utility => UTILITY,
        GroupLayer::Staff => OAK_GOLD,
    }
}

pub fn layer_badge(layer: GroupLayer) -> TextComponent {
    bold(layer.as_str(), layer_color(layer))
}

pub fn bool_badge(val: bool) -> TextComponent {
    if val {
        bold("true", SUCCESS)
    } else {
        bold("false", ERROR)
    }
}

pub fn verdict_badge(outcome: ResolutionOutcome) -> TextComponent {
    match outcome {
        ResolutionOutcome::Allow => bold("ALLOW", SUCCESS),
        ResolutionOutcome::Deny => bold("DENY", ERROR),
        ResolutionOutcome::Unset => bold("UNSET", WARN),
    }
}

pub fn group_row(
    name: &str,
    layer: GroupLayer,
    weight: i32,
    perms_count: usize,
    parents: &[String],
) -> TextComponent {
    let parents_str = if parents.is_empty() {
        "none".to_string()
    } else {
        parents.join(", ")
    };
    TextComponent::text("")
        .add_child(text("  • ", MUTED))
        .add_child(bold(name, WHITE))
        .add_child(text(" [", MUTED))
        .add_child(layer_badge(layer))
        .add_child(text("]", MUTED))
        .add_child(text("  weight=", MUTED))
        .add_child(text(&weight.to_string(), OAK_GOLD))
        .add_child(text("  perms=", MUTED))
        .add_child(text(&perms_count.to_string(), INFO))
        .add_child(text("  parents=", MUTED))
        .add_child(text(&parents_str, CREAM))
}

pub fn perm_row(node: &str, value: bool) -> TextComponent {
    TextComponent::text("")
        .add_child(text("  • ", MUTED))
        .add_child(text(node, INFO))
        .add_child(text(" = ", MUTED))
        .add_child(bool_badge(value))
}

pub fn check_line(
    player_name: &str,
    node: &str,
    outcome: ResolutionOutcome,
    source: &str,
    matched_rule: Option<&str>,
) -> TextComponent {
    let mut c = prefix()
        .add_child(bold(player_name, WHITE))
        .add_child(text(" · ", MUTED))
        .add_child(text(node, INFO))
        .add_child(text(" → ", MUTED))
        .add_child(verdict_badge(outcome))
        .add_child(text(" (", MUTED))
        .add_child(text(source, CREAM));
    if let Some(rule) = matched_rule {
        c = c
            .add_child(text(" via ", MUTED))
            .add_child(text(rule, OAK_GOLD));
    }
    c.add_child(text(")", MUTED))
}

pub fn diff_added(node: &str, val: bool) -> TextComponent {
    TextComponent::text("")
        .add_child(bold("  + ", SUCCESS))
        .add_child(text(node, CREAM))
        .add_child(text(" = ", MUTED))
        .add_child(bool_badge(val))
}

pub fn diff_removed(node: &str, val: bool) -> TextComponent {
    TextComponent::text("")
        .add_child(bold("  - ", ERROR))
        .add_child(text(node, MUTED))
        .add_child(text(" = ", MUTED))
        .add_child(bool_badge(val))
}

pub fn diff_changed(node: &str, a: bool, b: bool) -> TextComponent {
    TextComponent::text("")
        .add_child(bold("  ~ ", WARN))
        .add_child(text(node, CREAM))
        .add_child(text(": ", MUTED))
        .add_child(bool_badge(a))
        .add_child(text(" → ", MUTED))
        .add_child(bool_badge(b))
}

pub fn diff_meta(key: &str, a: Option<&str>, b: Option<&str>) -> TextComponent {
    TextComponent::text("")
        .add_child(bold("  ◈ ", INFO))
        .add_child(text(&format!("meta.{key}"), INFO))
        .add_child(text(": ", MUTED))
        .add_child(text(a.unwrap_or("<none>"), MUTED))
        .add_child(text(" → ", MUTED))
        .add_child(bold(b.unwrap_or("<none>"), WHITE))
}

pub fn audit_line(severity: &AuditSeverity, code: &str, message: &str) -> TextComponent {
    let (badge, color) = match severity {
        AuditSeverity::Warning => ("WARN", WARN),
        AuditSeverity::Info => ("INFO", INFO),
    };
    TextComponent::text("")
        .add_child(text("  [", MUTED))
        .add_child(bold(badge, color))
        .add_child(text(":", MUTED))
        .add_child(text(code, color))
        .add_child(text("] ", MUTED))
        .add_child(text(message, CREAM))
}

pub fn verbose_line(
    player_name: &str,
    node: &str,
    final_res: bool,
    source: &str,
    matched_rule: Option<&str>,
    world: &str,
    gm: &str,
) -> TextComponent {
    TextComponent::text("")
        .add_child(bold("OakPerms", OAK_GREEN))
        .add_child(text(" [verbose] ", MUTED))
        .add_child(bold(player_name, WHITE))
        .add_child(text(" · ", MUTED))
        .add_child(text(node, INFO))
        .add_child(text(" = ", MUTED))
        .add_child(bool_badge(final_res))
        .add_child(text(&format!(" ({source}"), MUTED))
        .add_child(text(
            &matched_rule
                .map(|r| format!(" via {r}"))
                .unwrap_or_default(),
            OAK_GOLD,
        ))
        .add_child(text(&format!(", {world}/{gm})"), MUTED))
}
