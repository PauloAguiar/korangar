use std::sync::Arc;

use std::ops::Mul;

use cgmath::Array;
use korangar_interface::application::Clip;
use korangar_simulation::ClientTick;

use crate::graphics::{Color, ScreenClip, ScreenPosition, ScreenSize};
use crate::input::Grabbed;
use crate::loaders::{ActionLoader, Sprite, SpriteLoader};
use crate::renderer::{GameInterfaceRenderer, SpriteRenderer};
use crate::world::{Actions, SpriteAnimationState};

const PICKUP_DURATION_MS: u32 = 150;

#[allow(dead_code)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum MouseCursorState {
    Default = 0,
    Dialog = 1,
    Click = 2,
    Unsure0 = 3,
    RotateCamera = 4,
    Attack = 5,
    Attack1 = 6,
    Warp = 7,
    NoAction = 8,
    Grab = 9,
    Unsure1 = 10,
    TargetSkill = 11,
    WarpFast = 12,
    Unsure3 = 13,
    /// Not an orignial state, represented as part of this enum to make the API
    /// more ergonomic. Will likely be refactored with this entire module at
    /// some point.
    HoverItem = 900,
    GrabResource,
    PickUpItem,
}

impl From<MouseCursorState> for usize {
    fn from(value: MouseCursorState) -> Self {
        value as usize
    }
}

pub struct MouseCursor {
    sprite: Arc<Sprite>,
    actions: Arc<Actions>,
    cursor_state: MouseCursorState,
    animation_state: SpriteAnimationState,
    locked_until: ClientTick,
    shown: bool,
}

impl MouseCursor {
    pub fn new(sprite_loader: &SpriteLoader, action_loader: &ActionLoader) -> Self {
        let sprite = sprite_loader.get_or_load("cursors.spr").unwrap();
        let actions = action_loader.get_or_load("cursors.act").unwrap();
        let animation_state = SpriteAnimationState::new(ClientTick(0));
        let locked_until = ClientTick(0);
        let shown = true;

        Self {
            sprite,
            actions,
            cursor_state: MouseCursorState::Default,
            animation_state,
            locked_until,
            shown,
        }
    }

    pub fn hide(&mut self) {
        self.shown = false;
    }

    pub fn show(&mut self) {
        self.shown = true;
    }

    pub fn update(&mut self, client_tick: ClientTick) {
        self.animation_state.update(client_tick);
    }

    pub fn set_state(&mut self, state: MouseCursorState, client_tick: ClientTick) {
        if client_tick.0 > self.locked_until.0 {
            // Cursor is unlocked
            if self.cursor_state != state {
                self.cursor_state = state;

                let base_offset = match state {
                    MouseCursorState::PickUpItem => {
                        // Lock the cursor.
                        self.locked_until = ClientTick(client_tick.0 + PICKUP_DURATION_MS);

                        usize::from(MouseCursorState::Grab)
                    }
                    MouseCursorState::GrabResource => usize::from(MouseCursorState::Grab),
                    MouseCursorState::HoverItem => usize::from(MouseCursorState::Grab),
                    regular => usize::from(regular),
                };

                self.animation_state.action_base_offset = base_offset;
                self.animation_state.start_time = client_tick;
            }
        } else if self.cursor_state == state {
            // Cursor is locked, but we can still extend the duration of the state.
            self.locked_until = ClientTick(client_tick.0 + PICKUP_DURATION_MS);
        }
    }

    /// Returns the textures, positions, and sizes for the current cursor frame
    /// so they can be painted in egui. Each entry is (texture, offset_x, offset_y, width, height).
    pub fn get_cursor_sprites(&self, scaling: f32, state_override: Option<MouseCursorState>) -> Vec<(Arc<crate::graphics::Texture>, f32, f32, f32, f32)> {
        if !self.shown {
            return Vec::new();
        }

        let cursor_state = state_override.unwrap_or(self.cursor_state);

        let direction = match cursor_state {
            MouseCursorState::Default | MouseCursorState::Click | MouseCursorState::RotateCamera => 0,
            _ => 7,
        };

        const HOVER_ITEM_FRAME: usize = 0;
        const PICKUP_FRAME: usize = 2;

        let frame_index = match cursor_state {
            MouseCursorState::HoverItem => Some(HOVER_ITEM_FRAME),
            MouseCursorState::PickUpItem => Some(PICKUP_FRAME),
            MouseCursorState::GrabResource => Some(PICKUP_FRAME),
            _ => None,
        };

        let action_index = self.animation_state.get_action_index(direction);
        let (action_index, frame_index) = if let Some(fi) = frame_index {
            (action_index, fi)
        } else {
            let delay = self.actions.delays[action_index % self.actions.delays.len()];
            let factor = delay * 50.0;
            let frame = (f64::from(self.animation_state.time) / f64::from(factor)) as usize;
            (action_index, frame)
        };

        let action = &self.actions.actions[action_index % self.actions.actions.len()];
        let motion = &action.motions[frame_index % action.motions.len()];

        let mut result = Vec::new();
        for sprite_clip in &motion.sprite_clips {
            let Some(texture) = self.sprite.textures.get(sprite_clip.sprite_number as usize) else {
                continue;
            };
            let offset = sprite_clip.position.map(|c| c as f32);
            let dimensions = sprite_clip
                .size
                .unwrap_or_else(|| {
                    let image_size = texture.get_size();
                    cgmath::Vector2::new(image_size.width, image_size.height)
                })
                .map(|c| c as f32);
            let zoom = sprite_clip.zoom.unwrap_or(1.0) * scaling;
            let zoom2 = sprite_clip.zoom2.unwrap_or_else(|| cgmath::Vector2::from_value(1.0));
            let final_size = dimensions.zip(zoom2, f32::mul) * zoom;

            result.push((texture.clone(), offset.x, offset.y, final_size.x, final_size.y));
        }
        result
    }

    #[allow(dead_code)]
    #[cfg_attr(feature = "debug", korangar_debug::profile("render mouse cursor"))]
    pub fn render(
        &self,
        renderer: &GameInterfaceRenderer,
        mouse_position: ScreenPosition,
        grabbed: Option<Grabbed>,
        color: Color,
        scaling: f32,
    ) {
        if !self.shown {
            return;
        }

        // Adjust the position of the mouse cursor based on the interface scale. At 1.0
        // the cursos is in the perfect position but for everything else the
        // sprite drifts from the mouse position. This might be cause by how we
        // scale sprites, needs further investigation.
        //
        // Values picked by testing. Can this be derived somehow?
        let mouse_position = ScreenPosition {
            left: mouse_position.left + 10.0 * (scaling - 1.0),
            top: mouse_position.top + 14.0 * (scaling - 1.0),
        };

        if let Some(grabbed) = grabbed {
            match grabbed {
                Grabbed::Texture(texture) => renderer.render_sprite(
                    texture.clone(),
                    mouse_position - ScreenSize::uniform(15.0 * scaling),
                    ScreenSize::uniform(30.0 * scaling),
                    ScreenClip::unbound(),
                    Color::WHITE,
                    false,
                ),
                Grabbed::Action(sprite, actions, animation_state) => actions.render_sprite(
                    renderer,
                    &sprite,
                    &animation_state,
                    mouse_position,
                    0,
                    ScreenClip::unbound(),
                    Color::WHITE,
                    scaling,
                ),
            }
        }

        // TODO: Figure out how this is actually supposed to work
        let direction = match self.cursor_state {
            MouseCursorState::Default | MouseCursorState::Click | MouseCursorState::RotateCamera => 0,
            _ => 7,
        };

        // TODO: Is there some deeper logic here?
        const HOVER_ITEM_FRAME: usize = 0;
        const PICKUP_FRAME: usize = 2;

        let frame_index = match self.cursor_state {
            MouseCursorState::HoverItem => Some(HOVER_ITEM_FRAME),
            MouseCursorState::PickUpItem => Some(PICKUP_FRAME),
            MouseCursorState::GrabResource => Some(PICKUP_FRAME),
            _ => None,
        };

        if let Some(frame_index) = frame_index {
            self.actions.render_sprite_frame(
                renderer,
                &self.sprite,
                self.animation_state.get_action_index(direction),
                frame_index,
                mouse_position,
                ScreenClip::unbound(),
                color,
                scaling,
            );
        } else {
            self.actions.render_sprite(
                renderer,
                &self.sprite,
                &self.animation_state,
                mouse_position,
                direction,
                ScreenClip::unbound(),
                color,
                scaling,
            );
        }
    }
}
