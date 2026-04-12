use hashbrown::HashMap;
#[cfg(feature = "debug")]
use korangar_debug::logging::{Colorize, print_debug};
use mlua::Lua;
use super::{Library, Table};
use crate::graphics::Color;
use crate::loaders::GameFileLoader;
use crate::world::library::LuaExt;

/// A single layer in a skill effect composition.
#[derive(Debug, Clone, PartialEq)]
pub enum EffectLayerDef {
    /// Flat colored square on the terrain.
    GroundDecal {
        color: Color,
        border_width: f32,
        transparency: f32,
        border_transparency: f32,
        /// Tile offsets from center. Each (dx, dy) spawns a decal on that tile.
        pattern: Vec<(i32, i32)>,
    },
    /// Transparent hemisphere.
    Dome { color: Color, radius: f32, height: f32 },
    /// Dynamic point light.
    PointLight { color: Color, intensity: f32, offset_y: f32 },
    /// Transparent vertical glow walls with fire billboards.
    GroundGlow {
        color: Color,
        /// Secondary color for flame tips.
        tip_color: Color,
        /// Height of the glow walls and fire.
        height: f32,
        /// Opacity of the glow walls (0.0-1.0).
        opacity: f32,
        /// Animation speed for fire.
        speed: f32,
    },
    /// Legacy STR sprite effect.
    LegacyStr { file: String, repeating: bool },
}

/// Skill effect definition with three quality levels.
#[derive(Debug, Clone)]
pub struct SkillEffectDef {
    /// Quality levels: index 0 = Low, 1 = Medium, 2 = High.
    pub levels: [Vec<EffectLayerDef>; 3],
}

/// Parses a hex color string like "#RRGGBBAA" or "#RRGGBB".
fn parse_color_hex(hex: &str) -> Option<Color> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    let r = channel(0..2)?;
    let g = channel(2..4)?;
    let b = channel(4..6)?;
    let a = if hex.len() == 8 { channel(6..8)? } else { 255 };
    Some(Color::rgba_u8(r, g, b, a))
}

/// Parses a color from a Lua value. Supports:
/// - Hex string: "#RRGGBBAA" or "#RRGGBB"
/// - Float table: {r, g, b} or {r, g, b, a} with values 0.0-1.0
fn parse_color(value: &mlua::Value) -> mlua::Result<Color> {
    match value {
        mlua::Value::String(s) => {
            let s = s.to_string_lossy();
            parse_color_hex(&s).ok_or_else(|| {
                mlua::Error::runtime(format!("invalid hex color format: {s}"))
            })
        }
        mlua::Value::Table(table) => {
            let r: f32 = table.get(1)?;
            let g: f32 = table.get(2)?;
            let b: f32 = table.get(3)?;
            let a: f32 = table.get(4).unwrap_or(1.0);
            Ok(Color::rgba(r, g, b, a))
        }
        _ => Err(mlua::Error::runtime("color must be a hex string or {r, g, b, a} table")),
    }
}

/// Parses a single effect layer from a Lua table.
fn parse_layer(table: &mlua::Table) -> mlua::Result<Option<EffectLayerDef>> {
    let layer_type: String = table.get("type")?;

    match layer_type.as_str() {
        "ground_decal" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let border_width: f32 = table.get("border_width").unwrap_or(0.06);
            let transparency: f32 = table.get("transparency").unwrap_or(0.2);
            let border_transparency: f32 = table.get("border_transparency").unwrap_or(0.7);
            let pattern = if let Ok(pattern_table) = table.get::<mlua::Table>("pattern") {
                let mut offsets = Vec::new();
                for pair in pattern_table.pairs::<i32, mlua::Table>() {
                    let (_, offset_table) = pair?;
                    let dx: i32 = offset_table.get(1)?;
                    let dy: i32 = offset_table.get(2)?;
                    offsets.push((dx, dy));
                }
                offsets
            } else {
                vec![(0, 0)]
            };
            Ok(Some(EffectLayerDef::GroundDecal {
                color,
                border_width,
                transparency,
                border_transparency,
                pattern,
            }))
        }
        "ground_glow" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let tip_color = if let Ok(v) = table.get::<mlua::Value>("tip_color") {
                parse_color(&v)?
            } else {
                Color::rgba(1.0, 0.9, 0.3, 1.0) // default yellow tips
            };
            let height: f32 = table.get("height").unwrap_or(5.0);
            let opacity: f32 = table.get("opacity").unwrap_or(0.3);
            let speed: f32 = table.get("speed").unwrap_or(1.5);
            Ok(Some(EffectLayerDef::GroundGlow {
                color,
                tip_color,
                height,
                opacity,
                speed,
            }))
        }
        "dome" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let radius: f32 = table.get("radius")?;
            let height: f32 = table.get("height")?;
            Ok(Some(EffectLayerDef::Dome { color, radius, height }))
        }
        "point_light" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let intensity: f32 = table.get("intensity")?;
            let offset_y: f32 = table.get("offset_y")?;
            Ok(Some(EffectLayerDef::PointLight {
                color,
                intensity,
                offset_y,
            }))
        }
        "legacy_str" => {
            let file: String = table.get("file")?;
            let repeating: bool = table.get("repeating").unwrap_or(false);
            Ok(Some(EffectLayerDef::LegacyStr { file, repeating }))
        }
        _ => {
            #[cfg(feature = "debug")]
            print_debug!(
                "[{}] unknown skill effect layer type: {}",
                "warning".yellow(),
                layer_type
            );
            Ok(None)
        }
    }
}

/// Parses the SKILL_EFFECTS global table from a Lua state into a HashMap.
/// The Lua table is keyed by numeric UnitId values (e.g. 0x85 for Pneuma).
pub fn parse_skill_effects(lua: &Lua) -> mlua::Result<HashMap<u32, SkillEffectDef>> {
    let globals = lua.globals();
    let skill_effects: mlua::Table = globals.get("SKILL_EFFECTS")?;
    let mut result = HashMap::new();

    for pair in skill_effects.pairs::<u32, mlua::Table>() {
        let (unit_id, levels_table) = pair?;

        let mut levels: [Vec<EffectLayerDef>; 3] = [Vec::new(), Vec::new(), Vec::new()];

        for level_index in 1..=3i32 {
            if let Ok(layers_table) = levels_table.get::<mlua::Table>(level_index) {
                for layer_pair in layers_table.pairs::<i32, mlua::Table>() {
                    let (_, layer_table) = layer_pair?;
                    if let Some(layer) = parse_layer(&layer_table)? {
                        levels[(level_index - 1) as usize].push(layer);
                    }
                }
            }
        }

        result.insert(unit_id as u32, SkillEffectDef { levels });
    }

    Ok(result)
}

impl Table for SkillEffectDef {
    type Key<'a> = u32;
    type Storage = HashMap<u32, Self>;

    fn load(game_file_loader: &GameFileLoader) -> mlua::Result<Self::Storage> {
        match Lua::load_from_game_files(game_file_loader, &[
            "data\\lua-scaffolding\\skill-effects.lua",
        ]) {
            Ok(state) => parse_skill_effects(&state),
            Err(_) => {
                #[cfg(feature = "debug")]
                korangar_debug::logging::print_debug!(
                    "[{}] skill-effects.lua not found, skill effects will use defaults",
                    "warning".yellow()
                );
                Ok(HashMap::new())
            }
        }
    }

    fn try_get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> Option<&'a Self>
    where
        Self: Sized,
    {
        library.skill_effect_table.get(&key)
    }

    fn get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> &'a Self
    where
        Self: Sized,
    {
        static DEFAULT: std::sync::LazyLock<SkillEffectDef> = std::sync::LazyLock::new(|| SkillEffectDef {
            levels: [Vec::new(), Vec::new(), Vec::new()],
        });
        Self::try_get(library, key).unwrap_or(&*DEFAULT)
    }
}

// ═══════════════════════════════════════════════════════════════
// Skill Visual Effects (entity-targeted, triggered by SkillId)
// ═══════════════════════════════════════════════════════════════

/// A single layer in a skill visual effect (applied to entities).
#[derive(Debug, Clone, PartialEq)]
pub enum SkillVisualLayerDef {
    /// Floating text that scrolls up and fades out.
    FloatingText { text: String, color: Color, duration: f32, font_size: f32 },
    /// Floating value from the packet (heal amount, etc.) that scrolls up and fades out.
    FloatingValue { color: Color, duration: f32, font_size: f32 },
    /// Brief color tint flash on the entity sprite.
    ColorFlash { color: Color, duration: f32 },
    /// Horizontal zig-zag shake on the entity sprite.
    ScreenWiggle { amplitude: f32, frequency: f32, duration: f32 },
    /// Transparent dome/shield around the entity.
    EntityDome { color: Color, radius: f32, height: f32, duration: f32 },
    /// Vertical light pillar descending onto the entity.
    LightPillar { color: Color, height: f32, duration: f32 },
    /// Camera-facing textured billboard with animation.
    TexturedBillboard {
        texture_path: String,
        color: Color,
        width: f32,
        height: f32,
        offset_y: f32,
        rotation_speed: f32,
        scale_from: f32,
        scale_to: f32,
        duration: f32,
        easing: String,
        fade_in: f32,
        fade_out: f32,
    },
    /// Vertical light beam (cylinder) descending/ascending on entity.
    VerticalBeam {
        color: Color,
        radius: f32,
        height: f32,
        duration: f32,
    },
    /// Flat ring around entity feet.
    AuraRing {
        color: Color,
        inner_radius: f32,
        outer_radius: f32,
        rotation_speed: f32,
        ring_opacity: f32,
        duration: f32,
    },
    /// A dome/shield that rises up from the ground and then fades.
    RisingShield {
        color: Color,
        radius: f32,
        height: f32,
        /// Time to rise from ground to full height (seconds).
        rise_time: f32,
        /// Total duration including rise + hold + fade.
        duration: f32,
    },
    /// Glowing spheres orbiting around the entity.
    OrbitingSpheres {
        color: Color,
        count: u32,
        orbit_radius: f32,
        sphere_radius: f32,
        height: f32,
        speed: f32,
        duration: f32,
    },
}

/// Skill visual effect definition with three quality levels.
#[derive(Debug, Clone)]
pub struct SkillVisualEffectDef {
    pub levels: [Vec<SkillVisualLayerDef>; 3],
}

/// Parses a single skill visual layer from a Lua table.
fn parse_visual_layer(table: &mlua::Table) -> mlua::Result<Option<SkillVisualLayerDef>> {
    let layer_type: String = table.get("type")?;

    match layer_type.as_str() {
        "floating_text" => {
            let text: String = table.get("text")?;
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let duration: f32 = table.get("duration").unwrap_or(1.5);
            let font_size: f32 = table.get("font_size").unwrap_or(20.0);
            Ok(Some(SkillVisualLayerDef::FloatingText { text, color, duration, font_size }))
        }
        "floating_value" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let duration: f32 = table.get("duration").unwrap_or(1.2);
            let font_size: f32 = table.get("font_size").unwrap_or(20.0);
            Ok(Some(SkillVisualLayerDef::FloatingValue { color, duration, font_size }))
        }
        "color_flash" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let duration: f32 = table.get("duration").unwrap_or(0.5);
            Ok(Some(SkillVisualLayerDef::ColorFlash { color, duration }))
        }
        "screen_wiggle" => {
            let amplitude: f32 = table.get("amplitude").unwrap_or(2.0);
            let frequency: f32 = table.get("frequency").unwrap_or(15.0);
            let duration: f32 = table.get("duration").unwrap_or(0.3);
            Ok(Some(SkillVisualLayerDef::ScreenWiggle { amplitude, frequency, duration }))
        }
        "entity_dome" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let radius: f32 = table.get("radius").unwrap_or(3.0);
            let height: f32 = table.get("height").unwrap_or(4.0);
            let duration: f32 = table.get("duration").unwrap_or(1.5);
            Ok(Some(SkillVisualLayerDef::EntityDome { color, radius, height, duration }))
        }
        "textured_billboard" => {
            let texture_path: String = table.get("texture")?;
            let color_value: mlua::Value = table.get("color").unwrap_or(mlua::Value::Nil);
            let color = if color_value == mlua::Value::Nil {
                Color::rgba(1.0, 1.0, 1.0, 1.0)
            } else {
                parse_color(&color_value)?
            };
            let width: f32 = table.get("width").unwrap_or(8.0);
            let height: f32 = table.get("height").unwrap_or(10.0);
            let offset_y: f32 = table.get("offset_y").unwrap_or(5.0);
            let rotation_speed: f32 = table.get("rotation_speed").unwrap_or(0.0);
            let scale_from: f32 = table.get("scale_from").unwrap_or(1.0);
            let scale_to: f32 = table.get("scale_to").unwrap_or(1.0);
            let duration: f32 = table.get("duration").unwrap_or(1.5);
            let easing: String = table.get("easing").unwrap_or_else(|_| "linear".to_string());
            let fade_in: f32 = table.get("fade_in").unwrap_or(0.1);
            let fade_out: f32 = table.get("fade_out").unwrap_or(0.3);
            Ok(Some(SkillVisualLayerDef::TexturedBillboard {
                texture_path,
                color,
                width,
                height,
                offset_y,
                rotation_speed,
                scale_from,
                scale_to,
                duration,
                easing,
                fade_in,
                fade_out,
            }))
        }
        "vertical_beam" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let radius: f32 = table.get("radius").unwrap_or(1.5);
            let height: f32 = table.get("height").unwrap_or(20.0);
            let duration: f32 = table.get("duration").unwrap_or(1.5);
            Ok(Some(SkillVisualLayerDef::VerticalBeam { color, radius, height, duration }))
        }
        "aura_ring" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let inner_radius: f32 = table.get("inner_radius").unwrap_or(2.0);
            let outer_radius: f32 = table.get("outer_radius").unwrap_or(4.0);
            let rotation_speed: f32 = table.get("rotation_speed").unwrap_or(1.0);
            let ring_opacity: f32 = table.get("ring_opacity").unwrap_or(0.6);
            let duration: f32 = table.get("duration").unwrap_or(2.0);
            Ok(Some(SkillVisualLayerDef::AuraRing {
                color,
                inner_radius,
                outer_radius,
                rotation_speed,
                ring_opacity,
                duration,
            }))
        }
        "rising_shield" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let radius: f32 = table.get("radius").unwrap_or(3.5);
            let height: f32 = table.get("height").unwrap_or(5.0);
            let rise_time: f32 = table.get("rise_time").unwrap_or(0.5);
            let duration: f32 = table.get("duration").unwrap_or(2.0);
            Ok(Some(SkillVisualLayerDef::RisingShield { color, radius, height, rise_time, duration }))
        }
        "orbiting_spheres" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let count: u32 = table.get("count").unwrap_or(3);
            let orbit_radius: f32 = table.get("orbit_radius").unwrap_or(4.0);
            let sphere_radius: f32 = table.get("sphere_radius").unwrap_or(0.8);
            let height: f32 = table.get("height").unwrap_or(5.0);
            let speed: f32 = table.get("speed").unwrap_or(2.0);
            let duration: f32 = table.get("duration").unwrap_or(2.0);
            Ok(Some(SkillVisualLayerDef::OrbitingSpheres {
                color,
                count,
                orbit_radius,
                sphere_radius,
                height,
                speed,
                duration,
            }))
        }
        "light_pillar" => {
            let color_value: mlua::Value = table.get("color")?;
            let color = parse_color(&color_value)?;
            let height: f32 = table.get("height").unwrap_or(15.0);
            let duration: f32 = table.get("duration").unwrap_or(1.0);
            Ok(Some(SkillVisualLayerDef::LightPillar { color, height, duration }))
        }
        _ => {
            #[cfg(feature = "debug")]
            print_debug!(
                "[{}] unknown skill visual layer type: {}",
                "warning".yellow(),
                layer_type
            );
            Ok(None)
        }
    }
}

/// Parses the SKILL_VISUAL_EFFECTS global table from a Lua state.
pub fn parse_skill_visual_effects(lua: &Lua) -> mlua::Result<HashMap<u32, SkillVisualEffectDef>> {
    let globals = lua.globals();
    let skill_effects: mlua::Table = globals.get("SKILL_VISUAL_EFFECTS")?;
    let mut result = HashMap::new();

    for pair in skill_effects.pairs::<u32, mlua::Table>() {
        let (skill_id, levels_table) = pair?;
        let mut levels: [Vec<SkillVisualLayerDef>; 3] = [Vec::new(), Vec::new(), Vec::new()];

        for level_index in 1..=3i32 {
            if let Ok(layers_table) = levels_table.get::<mlua::Table>(level_index) {
                for layer_pair in layers_table.pairs::<i32, mlua::Table>() {
                    let (_, layer_table) = layer_pair?;
                    if let Some(layer) = parse_visual_layer(&layer_table)? {
                        levels[(level_index - 1) as usize].push(layer);
                    }
                }
            }
        }

        result.insert(skill_id, SkillVisualEffectDef { levels });
    }

    Ok(result)
}

impl Table for SkillVisualEffectDef {
    type Key<'a> = u32;
    type Storage = HashMap<u32, Self>;

    fn load(game_file_loader: &GameFileLoader) -> mlua::Result<Self::Storage> {
        match Lua::load_from_game_files(game_file_loader, &[
            "data\\lua-scaffolding\\skill-effects.lua",
        ]) {
            Ok(state) => parse_skill_visual_effects(&state),
            Err(_) => Ok(HashMap::new()),
        }
    }

    fn try_get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> Option<&'a Self>
    where
        Self: Sized,
    {
        library.skill_visual_effect_table.get(&key)
    }

    fn get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> &'a Self
    where
        Self: Sized,
    {
        static DEFAULT: std::sync::LazyLock<SkillVisualEffectDef> = std::sync::LazyLock::new(|| SkillVisualEffectDef {
            levels: [Vec::new(), Vec::new(), Vec::new()],
        });
        Self::try_get(library, key).unwrap_or(&*DEFAULT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_lua_with(script: &str) -> Lua {
        let lua = Lua::new();
        lua.load(script).exec().unwrap();
        lua
    }

    #[test]
    fn parse_pneuma_all_levels() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "ground_decal", color = {0.33, 0.86, 0.42, 0.5}, radius = 5.0 },
                },
                [2] = {
                    { type = "ground_decal", color = {0.33, 0.86, 0.42, 0.3}, radius = 5.0 },
                    { type = "dome", color = {0.33, 0.86, 0.42, 0.4}, radius = 5.0, height = 4.0 },
                },
                [3] = {
                    { type = "ground_decal", color = {0.33, 0.86, 0.42, 0.3}, radius = 5.0 },
                    { type = "dome", color = {0.33, 0.86, 0.42, 0.4}, radius = 5.0, height = 4.0 },
                    { type = "point_light", color = {0.33, 0.86, 0.42}, intensity = 40.0, offset_y = 6.0 },
                },
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        assert_eq!(result.len(), 1);

        let pneuma = result.get(&0x85).unwrap();
        assert_eq!(pneuma.levels[0].len(), 1); // Low: 1 layer
        assert_eq!(pneuma.levels[1].len(), 2); // Medium: 2 layers
        assert_eq!(pneuma.levels[2].len(), 3); // High: 3 layers
    }

    #[test]
    fn parse_ground_decal_layer() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "ground_decal", color = {0.33, 0.86, 0.42, 0.5}, radius = 5.0 },
                },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let layer = &result[&0x85].levels[0][0];

        match layer {
            EffectLayerDef::GroundDecal { color, .. } => {
                assert!((color.red - 0.33).abs() < 0.01);
                assert!((color.green - 0.86).abs() < 0.01);
                assert!((color.blue - 0.42).abs() < 0.01);
                assert!((color.alpha - 0.5).abs() < 0.01);
            }
            _ => panic!("Expected GroundDecal layer"),
        }
    }

    #[test]
    fn parse_dome_layer() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "dome", color = {0.33, 0.86, 0.42, 0.4}, radius = 5.0, height = 4.0 },
                },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let layer = &result[&0x85].levels[0][0];

        match layer {
            EffectLayerDef::Dome { color, radius, height } => {
                assert!((color.alpha - 0.4).abs() < 0.01);
                assert!((radius - 5.0).abs() < 0.01);
                assert!((height - 4.0).abs() < 0.01);
            }
            _ => panic!("Expected Dome layer"),
        }
    }

    #[test]
    fn parse_point_light_layer() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "point_light", color = {0.33, 0.86, 0.42}, intensity = 40.0, offset_y = 6.0 },
                },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let layer = &result[&0x85].levels[0][0];

        match layer {
            EffectLayerDef::PointLight {
                color,
                intensity,
                offset_y,
            } => {
                assert!((color.red - 0.33).abs() < 0.01);
                assert!((color.alpha - 1.0).abs() < 0.01); // no alpha specified -> 1.0
                assert!((intensity - 40.0).abs() < 0.01);
                assert!((offset_y - 6.0).abs() < 0.01);
            }
            _ => panic!("Expected PointLight layer"),
        }
    }

    #[test]
    fn parse_legacy_str_layer() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x7F] = {
                [1] = {
                    { type = "legacy_str", file = "firewall.str", repeating = true },
                },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let layer = &result[&0x7F].levels[0][0];

        match layer {
            EffectLayerDef::LegacyStr { file, repeating } => {
                assert_eq!(file, "firewall.str");
                assert!(*repeating);
            }
            _ => panic!("Expected LegacyStr layer"),
        }
    }

    #[test]
    fn parse_legacy_str_defaults_repeating_false() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x7F] = {
                [1] = {
                    { type = "legacy_str", file = "test.str" },
                },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let layer = &result[&0x7F].levels[0][0];

        match layer {
            EffectLayerDef::LegacyStr { repeating, .. } => {
                assert!(!*repeating);
            }
            _ => panic!("Expected LegacyStr layer"),
        }
    }

    #[test]
    fn parse_multiple_effects() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = { { type = "ground_decal", color = {0.3, 0.8, 0.4, 0.5}, radius = 5.0 } },
                [2] = {},
                [3] = {},
            }
            SKILL_EFFECTS[0x7F] = {
                [1] = { { type = "legacy_str", file = "firewall.str", repeating = true } },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        assert_eq!(result.len(), 2);
        assert!(result.contains_key(&0x85));
        assert!(result.contains_key(&0x7F));
    }

    #[test]
    fn unknown_layer_type_skipped() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "ground_decal", color = {0.3, 0.8, 0.4, 0.5}, radius = 5.0 },
                    { type = "sparkle_magic", intensity = 100.0 },
                },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        // Unknown type is skipped, only the valid layer remains
        assert_eq!(result[&0x85].levels[0].len(), 1);
    }

    #[test]
    fn arbitrary_numeric_key_accepted() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0xFF] = {
                [1] = { { type = "ground_decal", color = {1.0, 0.0, 0.0, 1.0} } },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        assert_eq!(result.len(), 1);
        assert!(result.contains_key(&0xFF));
    }

    #[test]
    fn missing_required_field_errors() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "ground_decal" },
                },
                [2] = {},
                [3] = {},
            }
            "#,
        );

        // Missing "color" and "radius" should produce an error
        let result = parse_skill_effects(&lua);
        assert!(result.is_err());
    }

    #[test]
    fn empty_quality_levels_are_valid() {
        let lua = create_lua_with(
            r#"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {},
                [2] = {},
                [3] = {},
            }
            "#,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let pneuma = result.get(&0x85).unwrap();
        assert_eq!(pneuma.levels[0].len(), 0);
        assert_eq!(pneuma.levels[1].len(), 0);
        assert_eq!(pneuma.levels[2].len(), 0);
    }

    #[test]
    fn parse_hex_color_rgba() {
        let lua = create_lua_with(
            r##"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "ground_decal", color = "#55DC6CE6" },
                },
                [2] = {},
                [3] = {},
            }
            "##,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let layer = &result[&0x85].levels[0][0];

        match layer {
            EffectLayerDef::GroundDecal { color, .. } => {
                assert!((color.red - 85.0 / 255.0).abs() < 0.01);
                assert!((color.green - 220.0 / 255.0).abs() < 0.01);
                assert!((color.blue - 108.0 / 255.0).abs() < 0.01);
                assert!((color.alpha - 230.0 / 255.0).abs() < 0.01);
            }
            _ => panic!("Expected GroundDecal layer"),
        }
    }

    #[test]
    fn parse_hex_color_rgb_defaults_alpha_to_1() {
        let lua = create_lua_with(
            r##"
            SKILL_EFFECTS = {}
            SKILL_EFFECTS[0x85] = {
                [1] = {
                    { type = "point_light", color = "#FF1E00", intensity = 40.0, offset_y = 6.0 },
                },
                [2] = {},
                [3] = {},
            }
            "##,
        );

        let result = parse_skill_effects(&lua).unwrap();
        let layer = &result[&0x85].levels[0][0];

        match layer {
            EffectLayerDef::PointLight { color, .. } => {
                assert!((color.red - 1.0).abs() < 0.01);
                assert!((color.alpha - 1.0).abs() < 0.01);
            }
            _ => panic!("Expected PointLight layer"),
        }
    }

    #[test]
    fn parse_skill_visual_effects_agi_up() {
        let lua = create_lua_with(
            r##"
            SKILL_VISUAL_EFFECTS = {}
            SKILL_VISUAL_EFFECTS[29] = {
                [1] = {
                    { type = "floating_text", text = "AGI UP", color = "#66CCFFFF", duration = 1.5 },
                },
                [2] = {
                    { type = "color_flash", color = "#66CCFF80", duration = 0.5 },
                },
                [3] = {
                    { type = "color_flash", color = "#66CCFF60", duration = 0.8 },
                    { type = "screen_wiggle", amplitude = 2.0, frequency = 15.0, duration = 0.3 },
                },
            }
            "##,
        );

        let result = parse_skill_visual_effects(&lua).unwrap();
        assert_eq!(result.len(), 1);

        let agi = result.get(&29).unwrap();
        assert_eq!(agi.levels[0].len(), 1); // Low: 1 layer
        assert_eq!(agi.levels[1].len(), 1); // Medium: 1 layer
        assert_eq!(agi.levels[2].len(), 2); // High: 2 layers

        // Check floating text
        match &agi.levels[0][0] {
            SkillVisualLayerDef::FloatingText { text, duration, font_size, .. } => {
                assert_eq!(text, "AGI UP");
                assert!((duration - 1.5).abs() < 0.01);
            }
            _ => panic!("Expected FloatingText"),
        }

        // Check color flash
        match &agi.levels[1][0] {
            SkillVisualLayerDef::ColorFlash { duration, .. } => {
                assert!((duration - 0.5).abs() < 0.01);
            }
            _ => panic!("Expected ColorFlash"),
        }

        // Check screen wiggle
        match &agi.levels[2][1] {
            SkillVisualLayerDef::ScreenWiggle { amplitude, frequency, duration } => {
                assert!((amplitude - 2.0).abs() < 0.01);
                assert!((frequency - 15.0).abs() < 0.01);
                assert!((duration - 0.3).abs() < 0.01);
            }
            _ => panic!("Expected ScreenWiggle"),
        }
    }
}
