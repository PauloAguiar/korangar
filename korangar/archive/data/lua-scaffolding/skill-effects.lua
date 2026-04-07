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

-- Helper: define a simple buff effect with text + color flash + wiggle
local function buff_effect(text, color)
    return {
        [1] = {
            { type = "floating_text", text = text, color = color, duration = 1.5, font_size = 24.0 },
        },
        [2] = {
            { type = "floating_text", text = text, color = color, duration = 1.5, font_size = 24.0 },
            { type = "color_flash", color = color, duration = 0.5 },
        },
        [3] = {
            { type = "floating_text", text = text, color = color, duration = 1.5, font_size = 24.0 },
            { type = "color_flash", color = color, duration = 0.8 },
            { type = "screen_wiggle", amplitude = 0.8, frequency = 12.0, duration = 0.3 },
        },
    }
end

-- Helper: offensive/debuff effect with text + red-ish flash
local function debuff_effect(text, color)
    return {
        [1] = {
            { type = "floating_text", text = text, color = color, duration = 1.2, font_size = 22.0 },
        },
        [2] = {
            { type = "floating_text", text = text, color = color, duration = 1.2, font_size = 22.0 },
            { type = "color_flash", color = color, duration = 0.4 },
        },
        [3] = {
            { type = "floating_text", text = text, color = color, duration = 1.2, font_size = 22.0 },
            { type = "color_flash", color = color, duration = 0.6 },
            { type = "screen_wiggle", amplitude = 1.0, frequency = 14.0, duration = 0.2 },
        },
    }
end

-- Helper: heal effect with green flash
local function heal_effect(text)
    return {
        [1] = {
            { type = "floating_text", text = text, color = "#44FF66FF", duration = 1.2, font_size = 24.0 },
        },
        [2] = {
            { type = "floating_text", text = text, color = "#44FF66FF", duration = 1.2, font_size = 24.0 },
            { type = "color_flash", color = "#44FF6660", duration = 0.4 },
        },
        [3] = {
            { type = "floating_text", text = text, color = "#44FF66FF", duration = 1.2, font_size = 24.0 },
            { type = "color_flash", color = "#44FF6660", duration = 0.6 },
        },
    }
end

-- ── Healing ──────────────────────────────────────────────
SKILL_VISUAL_EFFECTS[28] = heal_effect("HEAL")                           -- Heal

-- ── Buffs (light blue / holy white / yellow) ─────────────
SKILL_VISUAL_EFFECTS[29] = buff_effect("AGI UP", "#66CCFFFF")            -- Increase AGI
SKILL_VISUAL_EFFECTS[35] = buff_effect("BLESSING", "#FFEE88FF")          -- Blessing
SKILL_VISUAL_EFFECTS[37] = buff_effect("ANGELUS", "#FFFFFFCC")           -- Angelus
SKILL_VISUAL_EFFECTS[42] = buff_effect("MAGNIFICAT", "#DDBBFFFF")        -- Magnificat
SKILL_VISUAL_EFFECTS[43] = buff_effect("GLORIA", "#FFD700FF")            -- Gloria
SKILL_VISUAL_EFFECTS[47] = buff_effect("IMPOSITIO", "#FFCC66FF")         -- Impositio Manus
SKILL_VISUAL_EFFECTS[48] = buff_effect("SUFFRAGIUM", "#CCDDFFFF")        -- Suffragium
SKILL_VISUAL_EFFECTS[49] = buff_effect("ASPERSIO", "#EEEEFFFF")          -- Aspersio
SKILL_VISUAL_EFFECTS[50] = buff_effect("SACRAMENTI", "#FFFFFFDD")        -- B.S. Sacramenti

-- ── Debuffs / Offensive ──────────────────────────────────
SKILL_VISUAL_EFFECTS[30] = debuff_effect("AGI DOWN", "#FF6666FF")        -- Decrease AGI
SKILL_VISUAL_EFFECTS[55] = debuff_effect("SILENCED", "#CC88FFFF")        -- Lex Divina
SKILL_VISUAL_EFFECTS[59] = debuff_effect("LEX AETERNA", "#FF44CCFF")     -- Lex Aeterna

-- ── Cure / Recovery ──────────────────────────────────────
SKILL_VISUAL_EFFECTS[36] = heal_effect("CURE")                           -- Cure
SKILL_VISUAL_EFFECTS[46] = heal_effect("RECOVERED")                      -- Status Recovery
SKILL_VISUAL_EFFECTS[52] = heal_effect("SLOW POISON")                    -- Slow Poison
SKILL_VISUAL_EFFECTS[60] = heal_effect("RECOVERY")                       -- Recovery

-- ── Resurrection ─────────────────────────────────────────
SKILL_VISUAL_EFFECTS[40] = {
    [1] = {
        { type = "floating_text", text = "RESURRECTION", color = "#FFD700FF", duration = 2.0, font_size = 24.0 },
    },
    [2] = {
        { type = "floating_text", text = "RESURRECTION", color = "#FFD700FF", duration = 2.0, font_size = 24.0 },
        { type = "color_flash", color = "#FFD70060", duration = 1.0 },
    },
    [3] = {
        { type = "floating_text", text = "RESURRECTION", color = "#FFD700FF", duration = 2.0, font_size = 24.0 },
        { type = "color_flash", color = "#FFD70060", duration = 1.5 },
        { type = "screen_wiggle", amplitude = 0.5, frequency = 8.0, duration = 0.5 },
    },
}

-- ── Holy Light (offensive spell) ─────────────────────────
SKILL_VISUAL_EFFECTS[38] = {
    [1] = {
        { type = "floating_text", text = "HOLY LIGHT", color = "#FFFFFFCC", duration = 1.0, font_size = 22.0 },
    },
    [2] = {
        { type = "color_flash", color = "#FFFFFF80", duration = 0.3 },
    },
    [3] = {
        { type = "color_flash", color = "#FFFFFF80", duration = 0.4 },
        { type = "screen_wiggle", amplitude = 1.2, frequency = 16.0, duration = 0.2 },
    },
}

-- ── Turn Undead ──────────────────────────────────────────
SKILL_VISUAL_EFFECTS[39] = {
    [1] = {
        { type = "floating_text", text = "TURN UNDEAD", color = "#FFD700FF", duration = 1.0, font_size = 22.0 },
    },
    [2] = {
        { type = "color_flash", color = "#FFD70080", duration = 0.5 },
    },
    [3] = {
        { type = "color_flash", color = "#FFD70080", duration = 0.6 },
        { type = "screen_wiggle", amplitude = 1.0, frequency = 14.0, duration = 0.25 },
    },
}

-- ── Ruwach (reveal hidden enemies) ───────────────────────
SKILL_VISUAL_EFFECTS[32] = buff_effect("RUWACH", "#EEDDFFFF")
