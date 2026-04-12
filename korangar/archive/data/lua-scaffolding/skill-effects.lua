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

-- Pneuma (0x85): server sends one event per tile, no pattern needed
SKILL_EFFECTS[0x85] = {
    [1] = {
        { type = "ground_decal", color = "#55DC6CFF", border_width = 0.08, transparency = 0.35, border_transparency = 0.8 },
    },
    [2] = {
        { type = "ground_decal", color = "#55DC6CFF", border_width = 0.08, transparency = 0.3, border_transparency = 0.8 },
        { type = "dome", color = "#55DC6C88", radius = 5.0, height = 4.0 },
    },
    [3] = {
        { type = "ground_decal", color = "#55DC6CFF", border_width = 0.08, transparency = 0.3, border_transparency = 0.8 },
        { type = "dome", color = "#55DC6C88", radius = 5.0, height = 4.0 },
        { type = "point_light", color = "#55DC6C", intensity = 40.0, offset_y = 6.0 },
    },
}

-- Dummyskill (0x86): gray marker for skill-blocked cells
SKILL_EFFECTS[0x86] = {
    [1] = {
        { type = "ground_decal", color = "#CCCCCCFF", border_width = 0.06, transparency = 0.3, border_transparency = 0.7 },
    },
    [2] = {
        { type = "ground_decal", color = "#CCCCCCFF", border_width = 0.06, transparency = 0.3, border_transparency = 0.7 },
    },
    [3] = {
        { type = "ground_decal", color = "#CCCCCCFF", border_width = 0.06, transparency = 0.3, border_transparency = 0.7 },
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

-- AL_RUWACH (24) - reveal hidden: large haunting spirit orbs seeking outward
SKILL_VISUAL_EFFECTS[24] = {
    [1] = { { type = "floating_text", text = "RUWACH", color = "#CCAAFFFF", duration = 1.5, font_size = 24.0 } },
    [2] = {
        { type = "floating_text", text = "RUWACH", color = "#CCAAFFFF", duration = 1.5, font_size = 24.0 },
        { type = "orbiting_spheres", color = "#CCAAFFDD", count = 3, orbit_radius = 8.0, sphere_radius = 1.5, height = 5.0, speed = 3.0, duration = 3.0 },
        { type = "color_flash", color = "#CCAAFF40", duration = 0.6 },
    },
    [3] = {
        { type = "floating_text", text = "RUWACH", color = "#CCAAFFFF", duration = 1.5, font_size = 24.0 },
        { type = "orbiting_spheres", color = "#CCAAFFDD", count = 3, orbit_radius = 10.0, sphere_radius = 2.0, height = 5.0, speed = 2.5, duration = 4.0 },
        { type = "color_flash", color = "#CCAAFF50", duration = 0.8 },
        { type = "entity_dome", color = "#CCAAFF18", radius = 10.0, height = 6.0, duration = 2.0 },
    },
}

-- AL_PNEUMA (25) - ground skill, no entity visual needed (ground effect handles it)

-- AL_HEAL (28) - show heal value
SKILL_VISUAL_EFFECTS[28] = heal_effect()

-- AL_INCAGI (29) - AGI UP: blue flash + wiggle
SKILL_VISUAL_EFFECTS[29] = buff_effect("AGI UP", "#66CCFFFF")

-- AL_DECAGI (30) - AGI DOWN: red debuff
SKILL_VISUAL_EFFECTS[30] = debuff_effect("AGI DOWN", "#FF6666FF")

-- AL_CRUCIS (32) - Signum Crucis: gold flash on target
SKILL_VISUAL_EFFECTS[32] = debuff_effect("SIGNUM CRUCIS", "#FFD700FF")

-- AL_ANGELUS (33) - Angelus: rising protective shield
SKILL_VISUAL_EFFECTS[33] = {
    [1] = { { type = "floating_text", text = "ANGELUS", color = "#FFFFFFCC", duration = 1.5, font_size = 24.0 } },
    [2] = {
        { type = "floating_text", text = "ANGELUS", color = "#FFFFFFCC", duration = 1.5, font_size = 24.0 },
        { type = "rising_shield", color = "#FFFFFF44", radius = 4.0, height = 6.0, rise_time = 0.4, duration = 2.0 },
    },
    [3] = {
        { type = "floating_text", text = "ANGELUS", color = "#FFFFFFCC", duration = 1.5, font_size = 24.0 },
        { type = "rising_shield", color = "#FFFFFF55", radius = 4.5, height = 7.0, rise_time = 0.4, duration = 2.5 },
        { type = "aura_ring", color = "#FFFFFF33", inner_radius = 3.0, outer_radius = 4.5, rotation_speed = 0.8, ring_opacity = 0.4, duration = 2.5 },
        { type = "color_flash", color = "#FFFFFF40", duration = 0.5 },
    },
}

-- AL_BLESSING (34) - Blessing: golden vertical beam + aura ring
SKILL_VISUAL_EFFECTS[34] = {
    [1] = { { type = "floating_text", text = "BLESSING", color = "#FFEE88FF", duration = 1.5, font_size = 24.0 } },
    [2] = {
        { type = "floating_text", text = "BLESSING", color = "#FFEE88FF", duration = 1.5, font_size = 24.0 },
        { type = "vertical_beam", color = "#FFEE8866", radius = 1.5, height = 15.0, duration = 1.2 },
    },
    [3] = {
        { type = "floating_text", text = "BLESSING", color = "#FFEE88FF", duration = 1.5, font_size = 24.0 },
        { type = "vertical_beam", color = "#FFEE8866", radius = 1.5, height = 18.0, duration = 1.5 },
        { type = "aura_ring", color = "#FFEE8855", inner_radius = 2.5, outer_radius = 4.0, rotation_speed = 1.5, ring_opacity = 0.5, duration = 2.0 },
        { type = "color_flash", color = "#FFEE8840", duration = 0.6 },
    },
}

-- AL_CURE (35) - Cure: green flash
SKILL_VISUAL_EFFECTS[35] = buff_effect("CURE", "#44FF66FF")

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

-- PR_IMPOSITIO (66) - weapon blessing: golden flash
SKILL_VISUAL_EFFECTS[66] = buff_effect("IMPOSITIO", "#FFCC66FF")

-- PR_SUFFRAGIUM (67) - cast speed buff: light blue
SKILL_VISUAL_EFFECTS[67] = buff_effect("SUFFRAGIUM", "#CCDDFFFF")

-- PR_ASPERSIO (68) - holy weapon: white vertical beam
SKILL_VISUAL_EFFECTS[68] = {
    [1] = { { type = "floating_text", text = "ASPERSIO", color = "#EEEEFFFF", duration = 1.5, font_size = 24.0 } },
    [2] = {
        { type = "floating_text", text = "ASPERSIO", color = "#EEEEFFFF", duration = 1.5, font_size = 24.0 },
        { type = "vertical_beam", color = "#EEEEFF66", radius = 1.2, height = 15.0, duration = 1.2 },
    },
    [3] = {
        { type = "floating_text", text = "ASPERSIO", color = "#EEEEFFFF", duration = 1.5, font_size = 24.0 },
        { type = "vertical_beam", color = "#EEEEFF66", radius = 1.5, height = 18.0, duration = 1.5 },
        { type = "aura_ring", color = "#EEEEFF44", inner_radius = 2.0, outer_radius = 3.5, rotation_speed = 2.0, ring_opacity = 0.4, duration = 1.5 },
        { type = "color_flash", color = "#EEEEFF40", duration = 0.5 },
    },
}

-- PR_BENEDICTIO (69) - ground skill, no entity visual
SKILL_VISUAL_EFFECTS[69] = buff_effect("BENEDICTIO", "#FFFFFFDD")

-- PR_SLOWPOISON (71)
SKILL_VISUAL_EFFECTS[71] = buff_effect("SLOW POISON", "#44FF66FF")

-- PR_STRECOVERY (72)
SKILL_VISUAL_EFFECTS[72] = buff_effect("RECOVERED", "#44FF66FF")

-- PR_KYRIE (73) - Kyrie Eleison: rising golden shield
SKILL_VISUAL_EFFECTS[73] = {
    [1] = { { type = "floating_text", text = "KYRIE", color = "#FFD700EE", duration = 1.5, font_size = 24.0 } },
    [2] = {
        { type = "floating_text", text = "KYRIE", color = "#FFD700EE", duration = 1.5, font_size = 24.0 },
        { type = "rising_shield", color = "#FFD70044", radius = 4.0, height = 7.0, rise_time = 0.3, duration = 2.5 },
    },
    [3] = {
        { type = "floating_text", text = "KYRIE", color = "#FFD700EE", duration = 1.5, font_size = 24.0 },
        { type = "rising_shield", color = "#FFD70055", radius = 4.5, height = 8.0, rise_time = 0.3, duration = 3.0 },
        { type = "aura_ring", color = "#FFD70033", inner_radius = 3.0, outer_radius = 5.0, rotation_speed = 1.0, ring_opacity = 0.4, duration = 3.0 },
        { type = "color_flash", color = "#FFD70040", duration = 0.5 },
    },
}

-- PR_MAGNIFICAT (74) - SP recovery: purple orbiting spheres
SKILL_VISUAL_EFFECTS[74] = {
    [1] = { { type = "floating_text", text = "MAGNIFICAT", color = "#DDBBFFFF", duration = 1.5, font_size = 24.0 } },
    [2] = {
        { type = "floating_text", text = "MAGNIFICAT", color = "#DDBBFFFF", duration = 1.5, font_size = 24.0 },
        { type = "orbiting_spheres", color = "#DDBBFFCC", count = 2, orbit_radius = 3.5, sphere_radius = 0.5, height = 4.0, speed = 1.8, duration = 2.5 },
    },
    [3] = {
        { type = "floating_text", text = "MAGNIFICAT", color = "#DDBBFFFF", duration = 1.5, font_size = 24.0 },
        { type = "orbiting_spheres", color = "#DDBBFFCC", count = 3, orbit_radius = 4.0, sphere_radius = 0.6, height = 4.0, speed = 2.0, duration = 3.0 },
        { type = "vertical_beam", color = "#DDBBFF44", radius = 1.5, height = 12.0, duration = 1.2 },
    },
}

-- PR_GLORIA (75) - Gloria: golden orbiting spheres + pillar
SKILL_VISUAL_EFFECTS[75] = {
    [1] = { { type = "floating_text", text = "GLORIA", color = "#FFD700FF", duration = 1.5, font_size = 24.0 } },
    [2] = {
        { type = "floating_text", text = "GLORIA", color = "#FFD700FF", duration = 1.5, font_size = 24.0 },
        { type = "orbiting_spheres", color = "#FFD700CC", count = 3, orbit_radius = 4.0, sphere_radius = 0.7, height = 5.0, speed = 2.5, duration = 2.5 },
    },
    [3] = {
        { type = "floating_text", text = "GLORIA", color = "#FFD700FF", duration = 1.5, font_size = 24.0 },
        { type = "orbiting_spheres", color = "#FFD700CC", count = 3, orbit_radius = 4.0, sphere_radius = 0.8, height = 5.0, speed = 3.0, duration = 3.0 },
        { type = "vertical_beam", color = "#FFD70066", radius = 2.0, height = 18.0, duration = 1.5 },
        { type = "aura_ring", color = "#FFD70044", inner_radius = 3.0, outer_radius = 5.0, rotation_speed = 1.0, ring_opacity = 0.5, duration = 2.0 },
    },
}

-- PR_LEXDIVINA (76) - silence debuff: purple
SKILL_VISUAL_EFFECTS[76] = debuff_effect("SILENCED", "#CC88FFFF")

-- PR_LEXAETERNA (78) - double damage debuff: pink
SKILL_VISUAL_EFFECTS[78] = debuff_effect("LEX AETERNA", "#FF44CCFF")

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
