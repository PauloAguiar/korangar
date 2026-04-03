//! Pure click routing logic.
//!
//! Extracts the click decision tree from `rendering.rs` into testable pure
//! functions. The main crate builds a [`ClickContext`] from game state, calls
//! [`resolve_frame_input`], and maps the returned [`ClickAction`]s to its own
//! types (InputEvent, interface method calls, cursor updates).

use crate::types::MouseClick;

// ── Input types (what the caller provides) ──────────────────────

/// All state needed to make click/cursor/scroll decisions for one frame.
///
/// The main crate builds this from its game state, input report, and
/// interface layout. All fields are simple value types — no GPU, no
/// rendering, no windowing.
#[derive(Debug, Clone)]
pub struct ClickContext {
    /// Mouse click detected this frame (with double-click detection).
    pub mouse_click: Option<MouseClick>,
    /// What the GPU picker resolved under the cursor.
    pub mouse_target: ClickTarget,
    /// Whether the mouse is hovering a UI window.
    pub is_interface_hovered: bool,
    /// Whether the player is in skill targeting mode.
    pub is_skill_targeting: bool,
    /// Whether the camera is currently being rotated (right-drag).
    pub is_rotating_camera: bool,
    /// Whether the user is dragging an item or skill.
    pub is_grabbing: bool,
    /// Whether the left mouse button is held this frame.
    pub left_mouse_button_down: bool,
    /// Whether any mouse button was released this frame.
    pub mouse_button_released: bool,
    /// Scroll delta (if any).
    pub scroll: Option<f32>,
    /// Tile the player is currently walking to (if in walk mode).
    pub last_walking_destination: Option<(u16, u16)>,
    /// Whether the player is in-game (not in menus).
    pub currently_playing: bool,
    /// Whether the debug camera is active (disables normal camera controls).
    #[cfg(feature = "debug")]
    pub use_debug_camera: bool,
}

/// What the GPU picker resolved under the mouse cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickTarget {
    /// Nothing — empty space or sky.
    Nothing,
    /// A walkable map tile.
    Tile { x: u16, y: u16 },
    /// An entity (NPC, monster, item, player, etc.).
    Entity(ClickEntity),
}

/// An entity under the mouse cursor, with pre-resolved type info.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClickEntity {
    /// The entity's network ID.
    pub entity_id: u32,
    /// What kind of entity this is (determines cursor and click behavior).
    pub kind: ClickEntityKind,
}

/// The kind of entity under the cursor.
///
/// The main crate determines this by checking its ground items list and
/// entity list before building the [`ClickContext`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickEntityKind {
    /// A dropped item on the ground.
    GroundItem,
    /// An NPC (shows dialog cursor).
    Npc,
    /// A monster (shows attack cursor).
    Monster,
    /// A warp portal (shows warp cursor).
    Warp,
    /// Another player.
    Player,
    /// Unknown entity type.
    Unknown,
}

// ── Output types (what the caller receives) ──────────────────────

/// The cursor visual state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorState {
    Default,
    RotateCamera,
    GrabResource,
    TargetSkill,
    HoverItem,
    Dialog,
    Warp,
    Attack,
}

/// An action decided by the click routing logic.
///
/// The main crate maps these to its own types: `InputEvent` for game/camera
/// actions, and direct interface method calls for UI interactions.
#[derive(Debug, Clone, PartialEq)]
pub enum ClickAction {
    /// Update the mouse cursor visual.
    SetCursor(CursorState),

    // ── Skill targeting ──
    /// Resolve the pending skill on the current target.
    ResolveSkillTarget(ClickTarget),
    /// Cancel skill targeting mode.
    CancelSkillTarget,

    // ── Interface interactions ──
    /// Forward the click to the interface (button hit, window focus, etc.).
    InterfaceClick(MouseClick),
    /// Unfocus the interface (clicked outside all windows).
    InterfaceUnfocus,
    /// Drop a dragged item/skill (mouse button released).
    InterfaceDrop,
    /// Scroll within the hovered interface element.
    InterfaceScroll(f32),

    // ── World interactions ──
    /// Pick up a ground item.
    PickUpItem { entity_id: u32 },
    /// Interact with an entity (talk to NPC, attack monster, etc.).
    InteractEntity { entity_id: u32 },
    /// Move the player to a tile.
    PlayerMove { x: u16, y: u16 },

    // ── Mouse mode changes ──
    /// Enter walk mode (continuous movement while held).
    SetWalkMode { x: u16, y: u16 },
    /// Enter camera rotation mode.
    SetRotateCameraMode,

    // ── Camera ──
    /// Reset camera rotation to default.
    ResetCameraRotation,
    /// Zoom the camera.
    CameraZoom(f32),

    // ── Debug ──
}

// ── Pure functions ──────────────────────────────────────────────

/// Determine the cursor visual state from the current context.
pub fn resolve_cursor(ctx: &ClickContext) -> CursorState {
    if ctx.is_rotating_camera {
        return CursorState::RotateCamera;
    }
    if ctx.is_grabbing {
        return CursorState::GrabResource;
    }
    if ctx.is_skill_targeting && !ctx.is_interface_hovered {
        return CursorState::TargetSkill;
    }

    match ctx.mouse_target {
        ClickTarget::Entity(entity) if !ctx.is_interface_hovered => match entity.kind {
            ClickEntityKind::GroundItem => CursorState::HoverItem,
            ClickEntityKind::Npc => CursorState::Dialog,
            ClickEntityKind::Warp => CursorState::Warp,
            ClickEntityKind::Monster => CursorState::Attack,
            ClickEntityKind::Player | ClickEntityKind::Unknown => CursorState::Default,
        },
        _ => CursorState::Default,
    }
}

/// Resolve all input actions for one frame.
///
/// Returns a list of [`ClickAction`]s that the main crate should execute.
/// The first action is always [`ClickAction::SetCursor`].
pub fn resolve_frame_input(ctx: &ClickContext) -> Vec<ClickAction> {
    let mut actions = Vec::new();

    // 1. Cursor state.
    actions.push(ClickAction::SetCursor(resolve_cursor(ctx)));

    // 2. Click routing.
    if let Some(button) = ctx.mouse_click {
        resolve_click(ctx, button, &mut actions);
    } else {
        // Continue-walk: left held, on a new tile, not skill targeting.
        resolve_continue_walk(ctx, &mut actions);
    }

    // 3. Drop on mouse release.
    if ctx.mouse_button_released {
        actions.push(ClickAction::InterfaceDrop);
    }

    // 4. Scroll routing.
    if let Some(delta) = ctx.scroll {
        if ctx.is_interface_hovered {
            actions.push(ClickAction::InterfaceScroll(delta));
        } else if !is_debug_camera(ctx) {
            actions.push(ClickAction::CameraZoom(delta));
        }
    }

    actions
}

/// Check if the debug camera is active (always false without the debug feature).
#[inline]
fn is_debug_camera(_ctx: &ClickContext) -> bool {
    #[cfg(feature = "debug")]
    {
        _ctx.use_debug_camera
    }
    #[cfg(not(feature = "debug"))]
    {
        false
    }
}

/// Route a mouse click.
fn resolve_click(ctx: &ClickContext, button: MouseClick, actions: &mut Vec<ClickAction>) {
    if ctx.is_skill_targeting && !ctx.is_interface_hovered {
        // Skill targeting: left resolves, right cancels.
        match button {
            MouseClick::Left | MouseClick::DoubleLeft => {
                actions.push(ClickAction::ResolveSkillTarget(ctx.mouse_target));
            }
            MouseClick::Right | MouseClick::DoubleRight => {
                actions.push(ClickAction::CancelSkillTarget);
            }
        }
        return;
    }

    if ctx.is_interface_hovered {
        actions.push(ClickAction::InterfaceClick(button));
        return;
    }

    // Clicked in the world — unfocus interface first.
    actions.push(ClickAction::InterfaceUnfocus);

    match button {
        MouseClick::Left | MouseClick::DoubleLeft => {
            resolve_left_click_world(ctx, actions);
        }
        MouseClick::Right => {
            if ctx.currently_playing && !is_debug_camera(ctx) {
                actions.push(ClickAction::SetRotateCameraMode);
            }
        }
        MouseClick::DoubleRight => {
            if ctx.currently_playing && !is_debug_camera(ctx) {
                actions.push(ClickAction::ResetCameraRotation);
            }
        }
    }
}

/// Route a left click in the world (not interface, not skill targeting).
fn resolve_left_click_world(ctx: &ClickContext, actions: &mut Vec<ClickAction>) {
    match ctx.mouse_target {
        ClickTarget::Nothing => {}
        ClickTarget::Entity(entity) => {
            if entity.kind == ClickEntityKind::GroundItem {
                actions.push(ClickAction::PickUpItem {
                    entity_id: entity.entity_id,
                });
            } else {
                actions.push(ClickAction::InteractEntity {
                    entity_id: entity.entity_id,
                });
            }
        }
        ClickTarget::Tile { x, y } => {
            actions.push(ClickAction::SetWalkMode { x, y });
            actions.push(ClickAction::PlayerMove { x, y });
        }
    }
}

/// Check for continuous walking (left held, new tile).
fn resolve_continue_walk(ctx: &ClickContext, actions: &mut Vec<ClickAction>) {
    if !ctx.left_mouse_button_down || ctx.is_skill_targeting {
        return;
    }

    let Some((last_x, last_y)) = ctx.last_walking_destination else {
        return;
    };

    if let ClickTarget::Tile { x, y } = ctx.mouse_target {
        if x != last_x || y != last_y {
            actions.push(ClickAction::SetWalkMode { x, y });
            actions.push(ClickAction::PlayerMove { x, y });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper to build a default context (nothing happening).
    fn base_ctx() -> ClickContext {
        ClickContext {
            mouse_click: None,
            mouse_target: ClickTarget::Nothing,
            is_interface_hovered: false,
            is_skill_targeting: false,
            is_rotating_camera: false,
            is_grabbing: false,
            left_mouse_button_down: false,
            mouse_button_released: false,
            scroll: None,
            last_walking_destination: None,
            currently_playing: true,
            #[cfg(feature = "debug")]
            use_debug_camera: false,
        }
    }

    /// Extract just the non-cursor actions from a result.
    fn non_cursor_actions(actions: &[ClickAction]) -> Vec<&ClickAction> {
        actions.iter().filter(|a| !matches!(a, ClickAction::SetCursor(_))).collect()
    }

    /// Get the cursor action from a result.
    fn cursor(actions: &[ClickAction]) -> CursorState {
        match &actions[0] {
            ClickAction::SetCursor(state) => *state,
            other => panic!("expected SetCursor, got {:?}", other),
        }
    }

    // ══════════════════════════════════════════════════════════════
    //  Cursor resolution
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn cursor_default_when_nothing() {
        let ctx = base_ctx();
        assert_eq!(resolve_cursor(&ctx), CursorState::Default);
    }

    #[test]
    fn cursor_rotate_camera_overrides_all() {
        let mut ctx = base_ctx();
        ctx.is_rotating_camera = true;
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 1,
            kind: ClickEntityKind::Monster,
        });
        assert_eq!(resolve_cursor(&ctx), CursorState::RotateCamera);
    }

    #[test]
    fn cursor_grab_resource_when_dragging() {
        let mut ctx = base_ctx();
        ctx.is_grabbing = true;
        assert_eq!(resolve_cursor(&ctx), CursorState::GrabResource);
    }

    #[test]
    fn cursor_target_skill_when_targeting_in_world() {
        let mut ctx = base_ctx();
        ctx.is_skill_targeting = true;
        ctx.is_interface_hovered = false;
        assert_eq!(resolve_cursor(&ctx), CursorState::TargetSkill);
    }

    #[test]
    fn cursor_default_when_skill_targeting_over_interface() {
        let mut ctx = base_ctx();
        ctx.is_skill_targeting = true;
        ctx.is_interface_hovered = true;
        assert_eq!(resolve_cursor(&ctx), CursorState::Default);
    }

    #[test]
    fn cursor_hover_item_for_ground_item() {
        let mut ctx = base_ctx();
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 42,
            kind: ClickEntityKind::GroundItem,
        });
        assert_eq!(resolve_cursor(&ctx), CursorState::HoverItem);
    }

    #[test]
    fn cursor_dialog_for_npc() {
        let mut ctx = base_ctx();
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 10,
            kind: ClickEntityKind::Npc,
        });
        assert_eq!(resolve_cursor(&ctx), CursorState::Dialog);
    }

    #[test]
    fn cursor_warp_for_warp_entity() {
        let mut ctx = base_ctx();
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 11,
            kind: ClickEntityKind::Warp,
        });
        assert_eq!(resolve_cursor(&ctx), CursorState::Warp);
    }

    #[test]
    fn cursor_attack_for_monster() {
        let mut ctx = base_ctx();
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 12,
            kind: ClickEntityKind::Monster,
        });
        assert_eq!(resolve_cursor(&ctx), CursorState::Attack);
    }

    #[test]
    fn cursor_default_for_player_entity() {
        let mut ctx = base_ctx();
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 13,
            kind: ClickEntityKind::Player,
        });
        assert_eq!(resolve_cursor(&ctx), CursorState::Default);
    }

    #[test]
    fn cursor_default_when_entity_hovered_over_interface() {
        let mut ctx = base_ctx();
        ctx.is_interface_hovered = true;
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 42,
            kind: ClickEntityKind::Monster,
        });
        assert_eq!(resolve_cursor(&ctx), CursorState::Default);
    }

    // ══════════════════════════════════════════════════════════════
    //  Skill targeting
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn skill_targeting_left_click_resolves() {
        let mut ctx = base_ctx();
        ctx.is_skill_targeting = true;
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Tile { x: 5, y: 10 };

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::ResolveSkillTarget(ClickTarget::Tile { x: 5, y: 10 }))));
    }

    #[test]
    fn skill_targeting_right_click_cancels() {
        let mut ctx = base_ctx();
        ctx.is_skill_targeting = true;
        ctx.mouse_click = Some(MouseClick::Right);

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::CancelSkillTarget)));
    }

    #[test]
    fn skill_targeting_over_interface_is_interface_click() {
        let mut ctx = base_ctx();
        ctx.is_skill_targeting = true;
        ctx.is_interface_hovered = true;
        ctx.mouse_click = Some(MouseClick::Left);

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceClick(MouseClick::Left))));
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::ResolveSkillTarget(_))));
    }

    // ══════════════════════════════════════════════════════════════
    //  Interface clicks
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn click_on_interface_forwards_to_interface() {
        let mut ctx = base_ctx();
        ctx.is_interface_hovered = true;
        ctx.mouse_click = Some(MouseClick::Left);

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceClick(MouseClick::Left))));
        // Should NOT unfocus.
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceUnfocus)));
    }

    // ══════════════════════════════════════════════════════════════
    //  World clicks
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn left_click_tile_moves_player() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Tile { x: 10, y: 20 };

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceUnfocus)));
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::PlayerMove { x: 10, y: 20 })));
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::SetWalkMode { x: 10, y: 20 })));
    }

    #[test]
    fn left_click_ground_item_picks_up() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 99,
            kind: ClickEntityKind::GroundItem,
        });

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::PickUpItem { entity_id: 99 })));
    }

    #[test]
    fn left_click_npc_interacts() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 55,
            kind: ClickEntityKind::Npc,
        });

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InteractEntity { entity_id: 55 })));
    }

    #[test]
    fn left_click_monster_interacts() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Entity(ClickEntity {
            entity_id: 77,
            kind: ClickEntityKind::Monster,
        });

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InteractEntity { entity_id: 77 })));
    }

    #[test]
    fn left_click_nothing_does_nothing_except_unfocus() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Nothing;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert_eq!(non_cursor.len(), 1); // Just InterfaceUnfocus
        assert!(matches!(non_cursor[0], ClickAction::InterfaceUnfocus));
    }

    #[test]
    fn right_click_starts_camera_rotation() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Right);
        ctx.currently_playing = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::SetRotateCameraMode)));
    }

    #[test]
    fn right_click_not_playing_does_nothing() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Right);
        ctx.currently_playing = false;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        // Just InterfaceUnfocus, no camera rotation.
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::SetRotateCameraMode)));
    }

    #[test]
    fn double_right_click_resets_camera() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::DoubleRight);
        ctx.currently_playing = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::ResetCameraRotation)));
    }

    #[test]
    fn double_right_click_not_playing_does_nothing() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::DoubleRight);
        ctx.currently_playing = false;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::ResetCameraRotation)));
    }

    // ══════════════════════════════════════════════════════════════
    //  Continue walk
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn continue_walk_on_new_tile() {
        let mut ctx = base_ctx();
        ctx.left_mouse_button_down = true;
        ctx.last_walking_destination = Some((5, 5));
        ctx.mouse_target = ClickTarget::Tile { x: 6, y: 5 };

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::PlayerMove { x: 6, y: 5 })));
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::SetWalkMode { x: 6, y: 5 })));
    }

    #[test]
    fn no_continue_walk_on_same_tile() {
        let mut ctx = base_ctx();
        ctx.left_mouse_button_down = true;
        ctx.last_walking_destination = Some((5, 5));
        ctx.mouse_target = ClickTarget::Tile { x: 5, y: 5 };

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::PlayerMove { .. })));
    }

    #[test]
    fn no_continue_walk_when_not_in_walk_mode() {
        let mut ctx = base_ctx();
        ctx.left_mouse_button_down = true;
        ctx.last_walking_destination = None;
        ctx.mouse_target = ClickTarget::Tile { x: 6, y: 5 };

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::PlayerMove { .. })));
    }

    #[test]
    fn no_continue_walk_when_skill_targeting() {
        let mut ctx = base_ctx();
        ctx.left_mouse_button_down = true;
        ctx.is_skill_targeting = true;
        ctx.last_walking_destination = Some((5, 5));
        ctx.mouse_target = ClickTarget::Tile { x: 6, y: 5 };

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::PlayerMove { .. })));
    }

    #[test]
    fn no_continue_walk_when_left_not_held() {
        let mut ctx = base_ctx();
        ctx.left_mouse_button_down = false;
        ctx.last_walking_destination = Some((5, 5));
        ctx.mouse_target = ClickTarget::Tile { x: 6, y: 5 };

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::PlayerMove { .. })));
    }

    // ══════════════════════════════════════════════════════════════
    //  Mouse button release → drop
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn mouse_release_produces_drop() {
        let mut ctx = base_ctx();
        ctx.mouse_button_released = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceDrop)));
    }

    #[test]
    fn no_drop_when_not_released() {
        let ctx = base_ctx();
        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceDrop)));
    }

    // ══════════════════════════════════════════════════════════════
    //  Scroll routing
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn scroll_over_interface_goes_to_interface() {
        let mut ctx = base_ctx();
        ctx.scroll = Some(10.0);
        ctx.is_interface_hovered = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceScroll(d) if (*d - 10.0).abs() < 0.01)));
    }

    #[test]
    fn scroll_in_world_zooms_camera() {
        let mut ctx = base_ctx();
        ctx.scroll = Some(-5.0);
        ctx.is_interface_hovered = false;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::CameraZoom(d) if (*d - (-5.0)).abs() < 0.01)));
    }

    #[test]
    fn no_scroll_action_when_no_scroll() {
        let ctx = base_ctx();
        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceScroll(_) | ClickAction::CameraZoom(_))));
    }

    // ══════════════════════════════════════════════════════════════
    //  Combined scenarios
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn no_click_no_scroll_idle_frame() {
        let ctx = base_ctx();
        let actions = resolve_frame_input(&ctx);
        assert_eq!(actions.len(), 1); // Only SetCursor
        assert_eq!(cursor(&actions), CursorState::Default);
    }

    #[test]
    fn click_and_scroll_same_frame() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Tile { x: 3, y: 4 };
        ctx.scroll = Some(2.0);

        let actions = resolve_frame_input(&ctx);
        assert!(non_cursor_actions(&actions).iter().any(|a| matches!(a, ClickAction::PlayerMove { x: 3, y: 4 })));
        assert!(non_cursor_actions(&actions).iter().any(|a| matches!(a, ClickAction::CameraZoom(_))));
    }

    #[test]
    fn click_and_release_same_frame() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Left);
        ctx.mouse_target = ClickTarget::Tile { x: 1, y: 1 };
        ctx.mouse_button_released = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::PlayerMove { .. })));
        assert!(non_cursor.iter().any(|a| matches!(a, ClickAction::InterfaceDrop)));
    }

    // ══════════════════════════════════════════════════════════════
    //  Debug marker (cfg-gated)
    // ══════════════════════════════════════════════════════════════

    // ══════════════════════════════════════════════════════════════
    //  Debug camera suppresses normal camera controls
    // ══════════════════════════════════════════════════════════════

    #[cfg(feature = "debug")]
    #[test]
    fn debug_camera_suppresses_right_click_rotation() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::Right);
        ctx.currently_playing = true;
        ctx.use_debug_camera = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::SetRotateCameraMode)));
    }

    #[cfg(feature = "debug")]
    #[test]
    fn debug_camera_suppresses_double_right_reset() {
        let mut ctx = base_ctx();
        ctx.mouse_click = Some(MouseClick::DoubleRight);
        ctx.currently_playing = true;
        ctx.use_debug_camera = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::ResetCameraRotation)));
    }

    #[cfg(feature = "debug")]
    #[test]
    fn debug_camera_suppresses_scroll_zoom() {
        let mut ctx = base_ctx();
        ctx.scroll = Some(5.0);
        ctx.use_debug_camera = true;

        let actions = resolve_frame_input(&ctx);
        let non_cursor = non_cursor_actions(&actions);
        assert!(!non_cursor.iter().any(|a| matches!(a, ClickAction::CameraZoom(_))));
    }
}
