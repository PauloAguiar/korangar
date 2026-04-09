#language slang 2026

import globals;
import forward;
import matrix;
import transform;
import sdsm;

// Instance data matching the Rust InstanceData struct.
public struct GroundEffectInstanceData {
    public var corner0: float4;  // decal: upper_left, dome: position
    public var corner1: float4;  // decal: upper_right, dome: (radius, height, 0, 0)
    public var corner2: float4;  // decal: lower_left
    public var corner3: float4;  // decal: lower_right
    public var color: float4;
    public var tip_color: float4;
    public var animation_timer: float;
    public var opacity: float;
    public var effect_type: uint;
    public var border_width: float;
    public var transparency: float;
    public var intensity: float;
    public var speed: float;
    public var _padding: float;
};

struct GroundEffectVertexInput {
    uint vertex_index : SV_VulkanVertexID;
    uint instance_index : SV_VulkanInstanceID;
};

struct GroundEffectVertexOutput {
    float4 position : SV_Position;
    [[vk::location(0)]] var world_position: float3;
    [[vk::location(1)]] var normal: float3;
    [[vk::location(2)]] var color: float4;
    [[vk::location(3)]] var opacity: float;
    [[vk::location(4)]] var animation_timer: float;
    [[vk::location(5)]] var uv: float2;        // decal: -1..1 local coords, dome: (0, local_y)
    [[vk::location(6)]] var effect_type: uint;
    [[vk::location(7)]] var border_width: float;
    [[vk::location(8)]] var transparency: float;
    [[vk::location(9)]] var tip_color: float4;
    [[vk::location(10)]] var intensity: float;
    [[vk::location(11)]] var speed: float;
};

[[vk::binding(0, 0)]] var global_uniforms: ConstantBuffer<GlobalUniforms>;
[[vk::binding(0, 1)]] var directional_light: ConstantBuffer<DirectionalLightUniforms>;
[[vk::binding(2, 1)]] var point_lights: StructuredBuffer<PointLight>;
[[vk::binding(3, 1)]] var light_count_texture: Texture2D<uint>;
[[vk::binding(4, 1)]] var tile_light_indices: StructuredBuffer<TileLightIndices>;
[[vk::binding(0, 2)]] var instance_data: StructuredBuffer<GroundEffectInstanceData>;

static const uint DOME_LON_SEGMENTS = 16;
static const uint DOME_LAT_SEGMENTS = 8;
static const uint DOME_TRIANGLES_PER_STRIP = 2;
static const uint DOME_VERTICES_PER_TRIANGLE = 3;
static const uint DOME_TOTAL_TRIANGLES = DOME_LON_SEGMENTS * DOME_LAT_SEGMENTS * DOME_TRIANGLES_PER_STRIP;
static const uint DOME_TOTAL_VERTICES = DOME_TOTAL_TRIANGLES * DOME_VERTICES_PER_TRIANGLE;

static const float PI = 3.14159265359;

// Decal: terrain-conforming quad using 4 corner positions, 6 vertices (2 triangles).
[ForceInline]
func decal_vertex(uint vertex_index, GroundEffectInstanceData inst) -> GroundEffectVertexOutput {
    // Map vertex index to corner + UV.
    // Triangle 1: UL(0), UR(1), LL(2)  Triangle 2: LL(2), UR(1), LR(3)
    float3 corners[4] = { inst.corner0.xyz, inst.corner1.xyz, inst.corner2.xyz, inst.corner3.xyz };
    float2 uvs[4] = { float2(-1, -1), float2(1, -1), float2(-1, 1), float2(1, 1) };
    uint indices[6] = { 0, 1, 2, 2, 1, 3 };

    uint idx = indices[min(vertex_index, 5)];
    float3 world_pos = corners[idx];
    float2 uv = uvs[idx];

    // Compute normal from the quad edges.
    float3 edge1 = corners[1] - corners[0];
    float3 edge2 = corners[2] - corners[0];
    float3 normal = normalize(cross(edge1, edge2));

    var output: GroundEffectVertexOutput;
    output.position = mul(global_uniforms.view_projection, float4(world_pos, 1.0));
    output.world_position = world_pos;
    output.normal = normal;
    output.color = inst.color;
    output.opacity = inst.opacity;
    output.animation_timer = inst.animation_timer;
    output.uv = uv;  // -1..1 range
    output.effect_type = inst.effect_type;
    output.border_width = inst.border_width;
    output.transparency = inst.transparency;
    output.tip_color = inst.tip_color;
    output.intensity = inst.intensity;
    output.speed = inst.speed;
    return output;
}

// Dome: procedural hemisphere from vertex IDs.
[ForceInline]
func dome_vertex(uint vertex_index, GroundEffectInstanceData inst) -> GroundEffectVertexOutput {
    // Map vertex_index to triangle, then to (lon, lat) grid cell.
    uint triangle_index = vertex_index / 3;
    uint corner = vertex_index % 3;

    uint strip = triangle_index / (DOME_TRIANGLES_PER_STRIP);
    uint tri_in_strip = triangle_index % DOME_TRIANGLES_PER_STRIP;

    uint lon = strip % DOME_LON_SEGMENTS;
    uint lat = strip / DOME_LON_SEGMENTS;

    // Grid cell corners (lon, lat) and (lon+1, lat+1)
    uint lon0 = lon;
    uint lon1 = (lon + 1) % DOME_LON_SEGMENTS;
    uint lat0 = lat;
    uint lat1 = lat + 1;

    uint2 grid_pos;
    if (tri_in_strip == 0) {
        // First triangle: (lon0,lat0), (lon1,lat0), (lon0,lat1)
        if (corner == 0) grid_pos = uint2(lon0, lat0);
        else if (corner == 1) grid_pos = uint2(lon1, lat0);
        else grid_pos = uint2(lon0, lat1);
    } else {
        // Second triangle: (lon1,lat0), (lon1,lat1), (lon0,lat1)
        if (corner == 0) grid_pos = uint2(lon1, lat0);
        else if (corner == 1) grid_pos = uint2(lon1, lat1);
        else grid_pos = uint2(lon0, lat1);
    }

    // Convert grid position to spherical coordinates.
    float phi = 2.0 * PI * float(grid_pos.x) / float(DOME_LON_SEGMENTS);
    float theta = 0.5 * PI * float(grid_pos.y) / float(DOME_LAT_SEGMENTS);

    float cos_theta = cos(theta);
    float sin_theta = sin(theta);
    float cos_phi = cos(phi);
    float sin_phi = sin(phi);

    // Local position on unit hemisphere (Y-up).
    float3 local_pos = float3(
        cos_theta * cos_phi,
        sin_theta,
        cos_theta * sin_phi
    );

    // For dome: position is in corner0.xyz, radius in corner1.x, height in corner1.y.
    float3 center = inst.corner0.xyz;
    float radius = inst.corner1.x;
    float dome_height = inst.corner1.y;

    // Scale by radius (XZ) and height (Y), offset by world position.
    float3 world_pos = center + float3(
        local_pos.x * radius,
        local_pos.y * dome_height,
        local_pos.z * radius
    );

    // Normal is the normalized local position on the hemisphere.
    float3 normal = normalize(local_pos);

    var output: GroundEffectVertexOutput;
    output.position = mul(global_uniforms.view_projection, float4(world_pos, 1.0));
    output.world_position = world_pos;
    output.normal = normal;
    output.color = inst.color;
    output.opacity = inst.opacity;
    output.animation_timer = inst.animation_timer;
    output.uv = float2(0.0, local_pos.y);
    output.effect_type = 1;
    output.border_width = 0.0;
    output.transparency = 0.0;
    output.tip_color = float4(0);
    output.intensity = 0.0;
    output.speed = 0.0;
    return output;
}

// Ring: flat quad on the ground with a circular ring SDF.
// Uses 6 vertices. Position from corner0.xyz, outer_radius from intensity, rotation from speed.
[ForceInline]
func ring_vertex(uint vertex_index, GroundEffectInstanceData inst) -> GroundEffectVertexOutput {
    float3 center = inst.corner0.xyz;
    float outer_radius = inst.intensity;
    float rotation = inst.animation_timer * inst.speed;

    float2 offsets[6] = {
        float2(-1, -1), float2(1, -1), float2(-1, 1),
        float2(-1, 1),  float2(1, -1), float2(1, 1)
    };

    uint idx = min(vertex_index, 5);
    float2 off = offsets[idx];

    // Apply rotation.
    float c = cos(rotation);
    float s = sin(rotation);
    float2 rotated = float2(off.x * c - off.y * s, off.x * s + off.y * c);

    float3 world_pos = center + float3(rotated.x * outer_radius, 0.1, rotated.y * outer_radius);

    var output: GroundEffectVertexOutput;
    output.position = mul(global_uniforms.view_projection, float4(world_pos, 1.0));
    output.world_position = world_pos;
    output.normal = float3(0.0, 1.0, 0.0);
    output.color = inst.color;
    output.opacity = inst.opacity;
    output.animation_timer = inst.animation_timer;
    output.uv = off; // -1..1 range
    output.effect_type = 3;
    output.border_width = inst.border_width; // inner_radius ratio
    output.transparency = inst.transparency;
    output.tip_color = float4(0);
    output.intensity = inst.intensity;
    output.speed = inst.speed;
    return output;
}

// Ring fragment: annulus shape with soft edges.
[ForceInline]
func ring_fragment(input: GroundEffectVertexOutput) -> float4 {
    float dist = length(input.uv); // 0 at center, 1 at outer edge
    float inner_ratio = input.border_width; // 0..1, proportion of outer radius

    // Discard outside the ring.
    if (dist > 1.0 || dist < inner_ratio - 0.05) {
        discard;
    }

    // Soft edges.
    float outer_edge = smoothstep(1.0, 0.95, dist);
    float inner_edge = smoothstep(inner_ratio - 0.05, inner_ratio + 0.05, dist);

    float ring_alpha = outer_edge * inner_edge * input.transparency;

    // Subtle pulsing.
    float pulse = 0.9 + 0.1 * sin(input.animation_timer * 3.0);
    ring_alpha *= pulse;

    float alpha = ring_alpha * input.color.a * input.opacity;

    if (alpha < 0.005) discard;

    return float4(input.color.rgb, alpha);
}

[[shader("vertex")]]
func vs_main(input: GroundEffectVertexInput) -> GroundEffectVertexOutput {
    let inst = instance_data[input.instance_index];

    if (inst.effect_type == 3) {
        // Ring
        if (input.vertex_index < 6) {
            return ring_vertex(input.vertex_index, inst);
        }
        var output: GroundEffectVertexOutput;
        output.position = float4(0, 0, 0, 1);
        output.world_position = float3(0);
        output.normal = float3(0, 1, 0);
        output.color = float4(0);
        output.opacity = 0;
        output.animation_timer = 0;
        output.uv = float2(0);
        output.effect_type = 3;
        output.border_width = 0.0;
        output.transparency = 0.0;
        output.tip_color = float4(0);
        output.intensity = 0.0;
        output.speed = 0.0;
        return output;
    } else if (inst.effect_type == 2) {
        // Glow walls (24 vertices)
        if (input.vertex_index < GLOW_VERTICES_PER_INSTANCE) {
            return glow_vertex(input.vertex_index, inst);
        }
        // Degenerate vertices beyond the box.
        var output: GroundEffectVertexOutput;
        output.position = float4(0, 0, 0, 1);
        output.world_position = float3(0);
        output.normal = float3(0, 1, 0);
        output.color = float4(0);
        output.opacity = 0;
        output.animation_timer = 0;
        output.uv = float2(0);
        output.effect_type = 2;
        output.border_width = 0.0;
        output.transparency = 0.0;
        output.tip_color = float4(0);
        output.intensity = 0.0;
        output.speed = 0.0;
        return output;
    } else if (inst.effect_type == 0) {
        // Decal
        if (input.vertex_index < 6) {
            return decal_vertex(input.vertex_index, inst);
        }
        // Degenerate vertices beyond the quad.
        var output: GroundEffectVertexOutput;
        output.position = float4(0, 0, 0, 1);
        output.world_position = float3(0);
        output.normal = float3(0, 1, 0);
        output.color = float4(0);
        output.opacity = 0;
        output.animation_timer = 0;
        output.uv = float2(0);
        output.effect_type = 0;
        output.border_width = 0.0;
        output.transparency = 0.0;
        output.tip_color = float4(0);
        output.intensity = 0.0;
        output.speed = 0.0;
        return output;
    } else {
        // Dome
        return dome_vertex(input.vertex_index, inst);
    }
}

// Decal fragment: rounded square with thin border.
[ForceInline]
func decal_fragment(input: GroundEffectVertexOutput) -> float4 {
    // UV is in -1..1 range across the quad.
    float2 uv = input.uv;

    // Rounded rectangle SDF: distance from a rounded box.
    float2 d = abs(uv) - float2(0.85, 0.85); // box half-size
    float corner_radius = 0.12;
    float sdf = length(max(d, float2(0.0))) + min(max(d.x, d.y), 0.0) - corner_radius;

    // Discard outside the rounded rect.
    if (sdf > input.border_width * 0.5 + 0.02) {
        discard;
    }

    // Subtle pulsing.
    float pulse = 0.95 + 0.05 * sin(input.animation_timer * 2.0);

    // Inner fill from transparency param.
    float inner_alpha = input.transparency;

    // Border along the edge of the rounded rect, width controlled by param.
    float half_bw = input.border_width * 0.5;
    float border = 1.0 - smoothstep(0.0, half_bw, abs(sdf));

    // Border transparency from Lua (stored in speed field for decals).
    float border_alpha = input.speed;

    // Soft outer fade.
    float outer_fade = 1.0 - smoothstep(-half_bw * 0.5, half_bw * 0.5 + 0.02, sdf);

    float alpha = (inner_alpha + border * border_alpha) * outer_fade * input.color.a * input.opacity * pulse;

    // Use the color directly, only slightly brighten the border.
    float3 color = input.color.rgb * (1.0 + border * 0.3);

    return float4(color, alpha);
}

// Dome fragment: fresnel edge glow.
[ForceInline]
func dome_fragment(input: GroundEffectVertexOutput) -> float4 {
    float3 view_dir = normalize(global_uniforms.camera_position.xyz - input.world_position);
    float fresnel = pow(1.0 - abs(dot(normalize(input.normal), view_dir)), 2.5);

    float pulse = 0.85 + 0.15 * sin(input.animation_timer * 2.0);

    // Slight base visibility + strong fresnel edges + pulse.
    float alpha = input.color.a * input.opacity * (0.15 + 0.6 * fresnel) * pulse;

    return float4(input.color.rgb, alpha);
}

// Glow effect: 4 wall quads with fire.
// 4 faces x 6 vertices = 24 vertices.
static const uint GLOW_VERTICES_PER_INSTANCE = 24;

[ForceInline]
func glow_vertex(uint vertex_index, GroundEffectInstanceData inst) -> GroundEffectVertexOutput {
    float glow_height = inst.intensity;

    float3 c0 = inst.corner0.xyz;
    float3 c1 = inst.corner1.xyz;
    float3 c2 = inst.corner2.xyz;
    float3 c3 = inst.corner3.xyz;

    float3 t0 = c0 + float3(0, glow_height, 0);
    float3 t1 = c1 + float3(0, glow_height, 0);
    float3 t2 = c2 + float3(0, glow_height, 0);
    float3 t3 = c3 + float3(0, glow_height, 0);

    uint face = vertex_index / 6;
    uint vert = vertex_index % 6;
    uint qi_table[6] = { 0, 1, 2, 2, 1, 3 };
    uint qi = qi_table[min(vert, 5)];

    float3 world_pos;
    float3 normal;
    float2 uv;

    switch (face) {
        case 0: {
            float3 v[4] = { c0, c1, t0, t1 };
            world_pos = v[qi];
            normal = normalize(cross(c1 - c0, t0 - c0));
            break;
        }
        case 1: {
            float3 v[4] = { c3, c2, t3, t2 };
            world_pos = v[qi];
            normal = normalize(cross(c2 - c3, t3 - c3));
            break;
        }
        case 2: {
            float3 v[4] = { c2, c0, t2, t0 };
            world_pos = v[qi];
            normal = normalize(cross(c0 - c2, t2 - c2));
            break;
        }
        default: {
            float3 v[4] = { c1, c3, t1, t3 };
            world_pos = v[qi];
            normal = normalize(cross(c3 - c1, t1 - c1));
            break;
        }
    }

    uv = float2(float(qi & 1) + float(face) * 5.7, float(1 - qi / 2));

    var output: GroundEffectVertexOutput;
    output.position = mul(global_uniforms.view_projection, float4(world_pos, 1.0));
    output.world_position = world_pos;
    output.normal = normal;
    output.color = inst.color;
    output.opacity = inst.opacity;
    output.animation_timer = inst.animation_timer;
    output.uv = uv * 2.0 - 1.0;
    output.effect_type = 2;
    output.border_width = 0.0;
    output.transparency = inst.transparency;
    output.tip_color = inst.tip_color;
    output.intensity = inst.intensity;
    output.speed = inst.speed;
    return output;
}

// Noise functions for procedural fire.
[ForceInline]
func hash21(p: float2) -> float {
    var p3 = fract(float3(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, float3(p3.y, p3.z, p3.x) + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

[ForceInline]
func noise2d(p: float2) -> float {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return lerp(
        lerp(hash21(i), hash21(i + float2(1, 0)), u.x),
        lerp(hash21(i + float2(0, 1)), hash21(i + float2(1, 1)), u.x),
        u.y
    );
}

[ForceInline]
func fbm(p: float2) -> float {
    var v = 0.0;
    var a = 0.5;
    var pos = p;
    for (var i = 0; i < 5; i++) {
        v += a * noise2d(pos);
        pos = pos * 2.0 + float2(0.13, 0.27);
        a *= 0.5;
    }
    return v;
}

// Glow fragment: tall walls with animated fire noise.
[ForceInline]
func glow_fragment(input: GroundEffectVertexOutput) -> float4 {
    float2 uv = input.uv * 0.5 + 0.5;
    float h = uv.y; // 0=top, 1=bottom
    float x = fract(uv.x);

    float glow_opacity = input.transparency;
    float time = input.animation_timer * input.speed;

    // Noise-driven fire pattern scrolling upward.
    float n1 = fbm(float2(x * 6.0, h * 4.0 + time * 1.2));
    float n2 = fbm(float2(x * 4.0 + 3.7, h * 3.0 + time * 0.8));
    float fire_noise = n1 * 0.6 + n2 * 0.4;

    // Fire shape: always visible at the base, noise-driven cutoff toward the top.
    // h=1 is bottom (base), h=0 is top.
    float base_strength = h * h; // strong at bottom, zero at top
    float noise_flame = smoothstep(0.3, 0.55, fire_noise); // noise-driven wispy parts
    float flame = max(base_strength, noise_flame * h);

    // Hard fade at very top to eliminate the top edge line.
    flame *= smoothstep(0.0, 0.1, h);

    // Fade at bottom to blend into the ground.
    flame *= smoothstep(1.0, 0.85, h);

    // Fade at horizontal edges to soften box corners.
    float cx = abs(x - 0.5) * 2.0;
    flame *= smoothstep(1.0, 0.4, cx);

    // Color: tip_color at top/cool areas, base color at hot core, white-hot at base center.
    float temperature = flame * h;
    float3 color = lerp(input.tip_color.rgb, input.color.rgb, saturate(temperature * 2.0));
    color += float3(1.0, 0.95, 0.7) * pow(saturate(temperature), 2.0) * 0.6;

    float alpha = flame * glow_opacity * input.color.a * input.opacity;

    if (alpha < 0.005) discard;

    return float4(color, alpha);
}

[[shader("pixel")]]
func fs_main(input: GroundEffectVertexOutput) -> ForwardEntityWboitOutput {
    if (input.opacity <= 0.01) {
        discard;
    }

    float4 frag_color;
    if (input.effect_type == 0) {
        frag_color = decal_fragment(input);
    } else if (input.effect_type == 2) {
        frag_color = glow_fragment(input);
    } else if (input.effect_type == 3) {
        frag_color = ring_fragment(input);
    } else {
        frag_color = dome_fragment(input);
    }

    float alpha = frag_color.a;
    if (alpha <= 0.001) {
        discard;
    }

    float3 color = frag_color.rgb;

    // Basic lighting: ambient + directional.
    float3 normal = normalize(input.normal);
    float3 ambient = global_uniforms.ambient_color.rgb;
    float3 light_dir = normalize(-directional_light.direction.xyz);
    float ndl = max(dot(light_dir, normal), 0.0);
    float3 directional = directional_light.color.rgb * ndl;

    // Point lights (tiled).
    let pixel_position = uint2(floor(input.position.xy));
    let tile_x = pixel_position.x / TILE_SIZE;
    let tile_y = pixel_position.y / TILE_SIZE;
    let tile_count_x = (global_uniforms.forward_size.x + TILE_SIZE - 1) / TILE_SIZE;
    let tile_index = tile_y * tile_count_x + tile_x;
    let light_count = light_count_texture.Load(int3(tile_x, tile_y, 0)).r;

    var point_light_contribution = float3(0.0);
    for (var i: uint = 0; i < light_count; i++) {
        let light_index = tile_light_indices[tile_index].indices[i];
        let light = point_lights[light_index];
        let to_light = normalize(light.position.xyz - input.world_position);
        let ndl_point = max(dot(to_light, normal), 0.0);
        let dist = length(light.position.xyz - input.world_position);
        let attenuation = calculate_attenuation(dist, light.range);
        point_light_contribution += light.color.rgb * 10.0 * ndl_point * attenuation;
    }

    float3 light_contributions = saturate(ambient + directional + point_light_contribution);
    // Mix between unlit effect color and lit color so the effect remains recognizable.
    color = lerp(color, color * light_contributions, 0.15);

    // WBOIT weight.
    let depth = input.position.z;
    let weight = clamp(pow(min(1.0, alpha * 10.0) + 0.01, 3.0) * 1e8 * pow(depth * 0.9, 3.0), 1e-2, 3e3);

    var output: ForwardEntityWboitOutput;
    output.accumulation = float4(color * alpha, alpha) * weight;
    output.revealage = alpha;
    output.depth = depth;
    return output;
}
