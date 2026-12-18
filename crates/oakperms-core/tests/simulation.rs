use std::collections::{BTreeMap, BTreeSet};

use oakperms_core::{
    AuditSeverity, Group, GroupLayer, PermContext, PermNode, PermissionEngine, ResolutionOutcome,
    Track,
};

fn build_rpg_server_engine() -> PermissionEngine {
    let mut engine = PermissionEngine::default();

    // Layer 1: Progression (default -> settler -> warden)
    // Immersive design: explicitly deny /home & /tpa so players use physical scrolls.
    engine.groups.groups.insert(
        "default".into(),
        Group {
            layer: GroupLayer::Progression,
            weight: 0,
            parents: vec![],
            permissions: vec![
                PermNode {
                    node: "friendlyoaks-core:command.coins".into(),
                    value: true,
                    world: None,
                    gamemode: None,
                    expires_at_secs: None,
                },
                PermNode {
                    node: "minecraft:command.home".into(),
                    value: false,
                    world: None,
                    gamemode: None,
                    expires_at_secs: None,
                },
                PermNode {
                    node: "minecraft:command.tpa".into(),
                    value: false,
                    world: None,
                    gamemode: None,
                    expires_at_secs: None,
                },
            ],
            meta: BTreeMap::from([
                ("badge".into(), "Wanderer".into()),
                ("color".into(), "#7FB36A".into()),
            ]),
        },
    );

    engine.groups.groups.insert(
        "settler".into(),
        Group {
            layer: GroupLayer::Progression,
            weight: 10,
            parents: vec!["default".into()],
            permissions: vec![PermNode {
                node: "friendlyoaks-core:waystones.place".into(),
                value: true,
                world: Some("minecraft:overworld".into()),
                gamemode: Some("survival".into()),
                expires_at_secs: None,
            }],
            meta: BTreeMap::from([
                ("badge".into(), "Settler".into()),
                ("color".into(), "#8FD16A".into()),
            ]),
        },
    );

    engine.groups.groups.insert(
        "warden".into(),
        Group {
            layer: GroupLayer::Progression,
            weight: 20,
            parents: vec!["settler".into()],
            permissions: vec![PermNode {
                node: "friendlyoaks-core:auction.listings.5".into(),
                value: true,
                world: None,
                gamemode: None,
                expires_at_secs: None,
            }],
            meta: BTreeMap::from([
                ("badge".into(), "Warden".into()),
                ("color".into(), "#64E5DF".into()),
            ]),
        },
    );

    // Layer 2: Utility / Supporter (independent of progression track)
    engine.groups.groups.insert(
        "supporter".into(),
        Group {
            layer: GroupLayer::Utility,
            weight: 15,
            parents: vec![],
            permissions: vec![PermNode {
                node: "friendlyoaks-core:cosmetic.hat".into(),
                value: true,
                world: None,
                gamemode: None,
                expires_at_secs: None,
            }],
            meta: BTreeMap::from([("suffix".into(), "✦".into())]),
        },
    );

    // Track for RPG progression
    engine.tracks.tracks.insert(
        "rpg".into(),
        Track {
            layer: GroupLayer::Progression,
            groups: vec!["default".into(), "settler".into(), "warden".into()],
        },
    );

    engine
}

#[test]
fn simulates_layered_rpg_progression_contexts_and_temp_supporter() {
    let mut engine = build_rpg_server_engine();
    let overworld_surv = PermContext {
        world: Some("minecraft:overworld"),
        gamemode: Some("survival"),
    };
    let overworld_adv = PermContext {
        world: Some("minecraft:overworld"),
        gamemode: Some("adventure"),
    };
    let nether_surv = PermContext {
        world: Some("minecraft:the_nether"),
        gamemode: Some("survival"),
    };

    // New player: /coins allowed, /home denied (immersive scrolls rule), waystones unset.
    assert_eq!(
        engine.check_cached(
            "p1",
            "friendlyoaks-core:command.coins",
            &overworld_surv,
            100
        ),
        ResolutionOutcome::Allow
    );
    assert_eq!(
        engine.check_cached("p1", "minecraft:command.home", &overworld_surv, 100),
        ResolutionOutcome::Deny
    );
    assert_eq!(
        engine.check_cached(
            "p1",
            "friendlyoaks-core:waystones.place",
            &overworld_surv,
            100
        ),
        ResolutionOutcome::Unset
    );

    // Grant temporary Supporter (expires at t=1000) and promote along RPG track.
    engine
        .add_user_group("p1", "supporter", None, None, Some(1000))
        .unwrap();
    assert_eq!(engine.promote("p1", "rpg").unwrap(), "default");
    assert_eq!(engine.promote("p1", "rpg").unwrap(), "settler");

    // In Overworld Survival, settler can place waystones; in Adventure or Nether, cannot.
    assert_eq!(
        engine.check_cached(
            "p1",
            "friendlyoaks-core:waystones.place",
            &overworld_surv,
            500
        ),
        ResolutionOutcome::Allow
    );
    assert_eq!(
        engine.check_cached(
            "p1",
            "friendlyoaks-core:waystones.place",
            &overworld_adv,
            500
        ),
        ResolutionOutcome::Unset
    );
    assert_eq!(
        engine.check_cached("p1", "friendlyoaks-core:waystones.place", &nether_surv, 500),
        ResolutionOutcome::Unset
    );

    // Supporter cosmetic active at t=500, and promoting to Warden does NOT strip Supporter.
    assert_eq!(engine.promote("p1", "rpg").unwrap(), "warden");
    assert_eq!(
        engine.check_cached("p1", "friendlyoaks-core:cosmetic.hat", &overworld_surv, 500),
        ResolutionOutcome::Allow
    );
    let summary = engine.user_summary("p1", &overworld_surv, 500);
    assert_eq!(summary.primary_group, "warden");
    assert_eq!(summary.badge.as_deref(), Some("Warden"));
    assert_eq!(summary.suffix.as_deref(), Some("✦"));

    // After supporter expires (t=1200), cache invalidated -> cosmetic is gone, Warden stays.
    engine.invalidate_user_cache("p1");
    assert_eq!(
        engine.check_cached(
            "p1",
            "friendlyoaks-core:cosmetic.hat",
            &overworld_surv,
            1200
        ),
        ResolutionOutcome::Unset
    );
    assert_eq!(
        engine.check_cached(
            "p1",
            "friendlyoaks-core:auction.listings.5",
            &overworld_surv,
            1200
        ),
        ResolutionOutcome::Allow
    );
}

#[test]
fn simulates_group_diff_and_governance_audit() {
    let mut engine = build_rpg_server_engine();

    // Diff default vs warden
    let diff = engine.diff_groups("default", "warden").unwrap();
    assert!(
        diff.added_perms
            .contains(&("friendlyoaks-core:waystones.place".into(), true))
    );
    assert!(
        diff.added_perms
            .contains(&("friendlyoaks-core:auction.listings.5".into(), true))
    );
    assert!(diff.meta_diffs.iter().any(|(k, _, _)| k == "badge"));

    // Introduce 3 governance issues to verify audit catches all of them:
    // 1) Redundant perm in warden already inherited from default
    engine
        .groups
        .groups
        .get_mut("warden")
        .unwrap()
        .permissions
        .push(PermNode {
            node: "friendlyoaks-core:command.coins".into(),
            value: true,
            world: None,
            gamemode: None,
            expires_at_secs: None,
        });
    // 2) Dangerous '*' wildcard in non-staff utility group
    engine
        .groups
        .groups
        .get_mut("supporter")
        .unwrap()
        .permissions
        .push(PermNode {
            node: "*".into(),
            value: true,
            world: None,
            gamemode: None,
            expires_at_secs: None,
        });
    // 3) Missing parent
    engine
        .groups
        .groups
        .get_mut("supporter")
        .unwrap()
        .parents
        .push("ghost_parent".into());

    let observed = BTreeSet::from(["friendlyoaks-core:command.coins".to_string()]);
    let report = engine.audit(&observed);
    let codes: Vec<&str> = report.findings.iter().map(|f| f.code).collect();
    assert!(codes.contains(&"redundant_perm"));
    assert!(codes.contains(&"dangerous_wildcard"));
    assert!(codes.contains(&"missing_parent"));
    assert!(codes.contains(&"unobserved_node"));
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == "dangerous_wildcard" && f.severity == AuditSeverity::Warning)
    );
}
