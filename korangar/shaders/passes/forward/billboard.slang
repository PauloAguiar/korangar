#language slang 2026

import globals;
import forward;
import matrix;
import transform;
import sdsm;

// Instance data for a textured billboard.
public struct BillboardInstanceData {
    public var position: float3;
    public var width: float;
    public var height: float;
    public var rotation: float;
    public var opacity: float;
    public var _padding: float;
    public var color: float4;
};

struct BillboardVertexInput {
    uint vertex_index : SV_VulkanVertexID;
    uint instance_index : SV_VulkanInstanceID;
};

struct BillboardVertexOutput {
    float4 position : SV_Position;
    [[vk::location(0)]] var world_position: float3;
    [[vk::location(1)]] var uv: float2;
    [[vk::location(2)]] var color: float4;
    [[vk::location(3)]] var opacity: float;
};

[[vk::binding(0, 0)]] var global_uniforms: ConstantBuffer<GlobalUniforms>;
[[vk::binding(2, 0)]] var linear_sampler: SamplerState;
[[vk::binding(0, 1)]] var directional_light: ConstantBuffer<DirectionalLightUniforms>;
[[vk::binding(0, 2)]] var instance_data: StructuredBuffer<BillboardInstanceData>;
[[vk::binding(0, 3)]] var billboard_texture: Texture2D;

[[shader("vertex")]]
func vs_main(input: BillboardVertexInput) -> BillboardVertexOutput {
    let inst = instance_data[input.instance_index];

    // Camera-facing billboard: use view matrix right and up vectors.
    float3 cam_right = float3(
        global_uniforms.view.getColumn(0).x,
        global_uniforms.view.getColumn(0).y,
        global_uniforms.view.getColumn(0).z
    );
    float3 cam_up = float3(
        global_uniforms.view.getColumn(1).x,
        global_uniforms.view.getColumn(1).y,
        global_uniforms.view.getColumn(1).z
    );

    // Apply rotation around the camera forward axis.
    if (abs(inst.rotation) > 0.001) {
        float c = cos(inst.rotation);
        float s = sin(inst.rotation);
        float3 r = cam_right * c + cam_up * s;
        float3 u = -cam_right * s + cam_up * c;
        cam_right = r;
        cam_up = u;
    }

    // Quad corners: 6 vertices (2 triangles).
    float2 offsets[6] = {
        float2(-0.5, -0.5), float2(0.5, -0.5), float2(-0.5, 0.5),
        float2(-0.5, 0.5),  float2(0.5, -0.5), float2(0.5, 0.5)
    };
    float2 uvs[6] = {
        float2(0, 0), float2(1, 0), float2(0, 1),
        float2(0, 1), float2(1, 0), float2(1, 1)
    };

    uint idx = min(input.vertex_index, 5);
    float2 off = offsets[idx];

    float3 world_pos = inst.position
        + cam_right * off.x * inst.width
        + cam_up * off.y * inst.height;

    var output: BillboardVertexOutput;
    output.position = mul(global_uniforms.view_projection, float4(world_pos, 1.0));
    output.world_position = world_pos;
    output.uv = uvs[idx];
    output.color = inst.color;
    output.opacity = inst.opacity;
    return output;
}

[[shader("pixel")]]
func fs_main(input: BillboardVertexOutput) -> ForwardEntityWboitOutput {
    let tex_color = billboard_texture.Sample(linear_sampler, input.uv);

    float alpha = tex_color.a * input.color.a * input.opacity;

    if (alpha < 0.01) {
        discard;
    }

    float3 color = tex_color.rgb * input.color.rgb;

    // Minimal lighting: just ambient so the texture colors are preserved.
    float3 ambient = global_uniforms.ambient_color.rgb;
    color = lerp(color, color * ambient, 0.2);

    // WBOIT weight.
    let depth = input.position.z;
    let weight = clamp(pow(min(1.0, alpha * 10.0) + 0.01, 3.0) * 1e8 * pow(depth * 0.9, 3.0), 1e-2, 3e3);

    var output: ForwardEntityWboitOutput;
    output.accumulation = float4(color * alpha, alpha) * weight;
    output.revealage = alpha;
    output.depth = depth;
    return output;
}
