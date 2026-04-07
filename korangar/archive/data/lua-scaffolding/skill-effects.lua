-- Skill effect definitions for the shader-based effect system.
-- Each skill unit is keyed by its numeric UnitId value and defines
-- effect layers at three quality levels: [1] = Low, [2] = Medium, [3] = High.
--
-- UnitId values (from ragnarok-packets UnitId enum, starting at 0x7E):
--   0x7E = Safetywall, 0x7F = Firewall, 0x80 = WarpWaiting,
--   0x81 = WarpActive, 0x82 = Benedictio, 0x83 = Sanctuary,
--   0x84 = Magnus, 0x85 = Pneuma, ...
--
-- Supported layer types:
--   "ground_decal" - flat colored square on the terrain
--     color = "#RRGGBBAA" or {r, g, b, a}
--     border_width = float (default 0.06)
--     transparency = float (default 0.2, inner fill opacity)
--     border_transparency = float (default 0.7, border opacity)
--     pattern = {{dx,dy}, ...} (default {{0,0}}, tile offsets from center)
--
--   "ground_glow" - transparent vertical walls with fire effect
--     color = "#RRGGBB", tip_color = "#RRGGBB"
--     height = float, opacity = float, speed = float
--
--   "dome" - transparent hemisphere
--     color = "#RRGGBBAA", radius = float, height = float
--
--   "point_light" - dynamic point light
--     color = "#RRGGBB", intensity = float, offset_y = float
--
--   "legacy_str" - legacy STR sprite effect
--     file = "filename.str", repeating = bool

SKILL_EFFECTS = {}

-- Pneuma (0x85): cross pattern (center + 1 tile in each cardinal direction)
local pneuma_pattern = {{0,0}, {1,0}, {-1,0}, {0,1}, {0,-1}}

SKILL_EFFECTS[0x85] = {
    -- Low: just colored squares on the ground
    [1] = {
        { type = "ground_decal", color = "#55DC6CE6", border_width = 0.08, transparency = 0.15, pattern = pneuma_pattern },
    },
    -- Medium: green transparent dome + decals
    [2] = {
        { type = "ground_decal", color = "#55DC6CB3", border_width = 0.08, transparency = 0.1, pattern = pneuma_pattern },
        { type = "dome", color = "#55DC6C66", radius = 5.0, height = 4.0 },
    },
    -- High: dome + decals + point light for illumination
    [3] = {
        { type = "ground_decal", color = "#55DC6CB3", border_width = 0.2, transparency = 0.1, pattern = pneuma_pattern },
        { type = "dome", color = "#55DC6C66", radius = 5.0, height = 20.0 },
        { type = "point_light", color = "#55DC6C", intensity = 40.0, offset_y = 6.0 },
    },
}

-- Firewall (0x7F): one event per tile from server
SKILL_EFFECTS[0x7F] = {
    -- Low: just a fiery ground decal
    [1] = {
        { type = "ground_decal", color = "#FF3300CC", border_width = 0.1, transparency = 0.3 },
    },
    -- Medium: decal + fire glow walls
    [2] = {
        { type = "ground_decal", color = "#FF3300AA", border_width = 0.08, transparency = 0.2 },
        { type = "ground_glow", color = "#FF3300", tip_color = "#FFCC33", height = 10.0, opacity = 0.7, speed = 2.0 },
    },
    -- High: decal + taller fire glow walls + point light
    [3] = {
        { type = "ground_decal", color = "#FF3300AA", border_width = 0.08, transparency = 0.2 },
        { type = "ground_glow", color = "#FF2200", tip_color = "#FFEE44", height = 14.0, opacity = 0.8, speed = 2.5 },
        { type = "point_light", color = "#FF4400", intensity = 40.0, offset_y = 6.0 },
    },
}

-- ═══════════════════════════════════════════════════════════
-- Skill Visual Effects (triggered by DisplaySkillEffectNoDamagePacket)
-- Keyed by numeric SkillId. Quality levels: [1]=Low, [2]=Medium, [3]=High
--
-- Supported layer types:
--   "floating_text" - text that scrolls up and fades out above entity
--     text = "string", color = "#RRGGBBAA", duration = float (seconds)
--
--   "color_flash" - brief color tint on the entity sprite
--     color = "#RRGGBBAA", duration = float (seconds)
--
--   "screen_wiggle" - zig-zag horizontal shake on the entity sprite
--     amplitude = float (pixels), frequency = float (Hz), duration = float (seconds)
-- ═══════════════════════════════════════════════════════════

SKILL_VISUAL_EFFECTS = {}

-- Increase AGI (skill_id = 29)
SKILL_VISUAL_EFFECTS[29] = {
    [1] = {
        { type = "floating_text", text = "AGI UP", color = "#66CCFFFF", duration = 1.5, font_size = 24.0 },
    },
    [2] = {
        { type = "floating_text", text = "AGI UP", color = "#66CCFFFF", duration = 1.5, font_size = 24.0 },
        { type = "color_flash", color = "#66CCFF80", duration = 0.5 },
    },
    [3] = {
        { type = "floating_text", text = "AGI UP", color = "#66CCFFFF", duration = 1.5, font_size = 24.0 },
        { type = "color_flash", color = "#66CCFF60", duration = 0.8 },
        { type = "screen_wiggle", amplitude = 0.8, frequency = 12.0, duration = 0.3 },
    },
}
