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

-- Helper: heal effect with green flash (shows numeric value)
local function heal_effect()
    return {
        [1] = {
            { type = "floating_value", color = "#44FF66FF", duration = 1.2, font_size = 24.0 },
        },
        [2] = {
            { type = "floating_value", color = "#44FF66FF", duration = 1.2, font_size = 24.0 },
            { type = "color_flash", color = "#44FF6660", duration = 0.4 },
        },
        [3] = {
            { type = "floating_value", color = "#44FF66FF", duration = 1.2, font_size = 24.0 },
            { type = "color_flash", color = "#44FF6660", duration = 0.6 },
        },
    }
end

-- ═══════════════════════════════════════════════════════════
-- Acolyte Skills (AL_) - IDs from rathena db/re/skill_db.yml
-- ═══════════════════════════════════════════════════════════

SKILL_VISUAL_EFFECTS[24] = buff_effect("RUWACH", "#EEDDFFFF")            -- AL_RUWACH (24)
SKILL_VISUAL_EFFECTS[25] = buff_effect("PNEUMA", "#88DDFFFF")            -- AL_PNEUMA (25)
SKILL_VISUAL_EFFECTS[28] = heal_effect()                                 -- AL_HEAL (28)
SKILL_VISUAL_EFFECTS[29] = buff_effect("AGI UP", "#66CCFFFF")            -- AL_INCAGI (29)
SKILL_VISUAL_EFFECTS[30] = debuff_effect("AGI DOWN", "#FF6666FF")        -- AL_DECAGI (30)
SKILL_VISUAL_EFFECTS[32] = debuff_effect("SIGNUM CRUCIS", "#FFD700FF")   -- AL_CRUCIS (32)
SKILL_VISUAL_EFFECTS[33] = buff_effect("ANGELUS", "#FFFFFFCC")           -- AL_ANGELUS (33)
SKILL_VISUAL_EFFECTS[34] = buff_effect("BLESSING", "#FFEE88FF")          -- AL_BLESSING (34)
SKILL_VISUAL_EFFECTS[35] = buff_effect("CURE", "#44FF66FF")              -- AL_CURE (35)

-- AL_HOLYLIGHT (156)
SKILL_VISUAL_EFFECTS[156] = {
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

-- ═══════════════════════════════════════════════════════════
-- Priest Skills (PR_) - IDs from rathena db/re/skill_db.yml
-- ═══════════════════════════════════════════════════════════

SKILL_VISUAL_EFFECTS[66] = buff_effect("IMPOSITIO", "#FFCC66FF")         -- PR_IMPOSITIO (66)
SKILL_VISUAL_EFFECTS[67] = buff_effect("SUFFRAGIUM", "#CCDDFFFF")        -- PR_SUFFRAGIUM (67)
SKILL_VISUAL_EFFECTS[68] = buff_effect("ASPERSIO", "#EEEEFFFF")          -- PR_ASPERSIO (68)
SKILL_VISUAL_EFFECTS[69] = buff_effect("BENEDICTIO", "#FFFFFFDD")        -- PR_BENEDICTIO (69)
SKILL_VISUAL_EFFECTS[71] = buff_effect("SLOW POISON", "#44FF66FF")       -- PR_SLOWPOISON (71)
SKILL_VISUAL_EFFECTS[72] = buff_effect("RECOVERED", "#44FF66FF")         -- PR_STRECOVERY (72)
SKILL_VISUAL_EFFECTS[73] = buff_effect("KYRIE", "#FFFFFFEE")             -- PR_KYRIE (73)
SKILL_VISUAL_EFFECTS[74] = buff_effect("MAGNIFICAT", "#DDBBFFFF")        -- PR_MAGNIFICAT (74)
SKILL_VISUAL_EFFECTS[75] = buff_effect("GLORIA", "#FFD700FF")            -- PR_GLORIA (75)
SKILL_VISUAL_EFFECTS[76] = debuff_effect("SILENCED", "#CC88FFFF")        -- PR_LEXDIVINA (76)
SKILL_VISUAL_EFFECTS[78] = debuff_effect("LEX AETERNA", "#FF44CCFF")     -- PR_LEXAETERNA (78)

-- PR_TURNUNDEAD (77)
SKILL_VISUAL_EFFECTS[77] = {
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

-- PR_REDEMPTIO (1014)
SKILL_VISUAL_EFFECTS[1014] = {
    [1] = {
        { type = "floating_text", text = "REDEMPTIO", color = "#FFD700FF", duration = 2.0, font_size = 24.0 },
    },
    [2] = {
        { type = "floating_text", text = "REDEMPTIO", color = "#FFD700FF", duration = 2.0, font_size = 24.0 },
        { type = "color_flash", color = "#FFD70060", duration = 1.0 },
    },
    [3] = {
        { type = "floating_text", text = "REDEMPTIO", color = "#FFD700FF", duration = 2.0, font_size = 24.0 },
        { type = "color_flash", color = "#FFD70060", duration = 1.5 },
        { type = "screen_wiggle", amplitude = 0.5, frequency = 8.0, duration = 0.5 },
    },
}
