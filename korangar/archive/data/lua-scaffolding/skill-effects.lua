-- Skill effect definitions for the shader-based effect system.
-- Each skill unit is keyed by its UnitId name and defines effect layers
-- at three quality levels: [1] = Low, [2] = Medium, [3] = High.
--
-- Supported layer types:
--   "ground_decal" - flat colored square on the terrain
--     color = "#RRGGBBAA" or {r, g, b, a}
--     border_width = float (default 0.06, range ~0.02-0.2)
--     transparency = float (default 0.2, inner fill opacity 0.0-1.0)
--     pattern = {{dx,dy}, ...} (default {{0,0}}, tile offsets from center)
--
--   "dome" - transparent hemisphere
--     color = "#RRGGBBAA" or {r, g, b, a}, radius = float, height = float
--
--   "point_light" - dynamic point light
--     color = "#RRGGBB" or {r, g, b}, intensity = float, offset_y = float
--
--   "legacy_str" - legacy STR sprite effect
--     file = "filename.str", repeating = bool

SKILL_EFFECTS = {}

-- Pneuma: cross pattern (center + 1 tile in each cardinal direction)
local pneuma_pattern = {{0,0}, {1,0}, {-1,0}, {0,1}, {0,-1}}

SKILL_EFFECTS["Pneuma"] = {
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
        { type = "ground_decal", color = "#55DC6CB3", border_width = 0.3, transparency = 0.3, pattern = pneuma_pattern },
        { type = "dome", color = "#55DC6C66", radius = 9.0, height = 23.0 },
        { type = "point_light", color = "#55DC6C", intensity = 10.0, offset_y = 6.0 },
    },
}

SKILL_EFFECTS["Firewall"] = {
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
