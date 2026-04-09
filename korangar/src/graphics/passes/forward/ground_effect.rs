use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use wgpu::util::StagingBelt;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType,
    BlendComponent, BlendFactor, BlendOperation, BlendState, BufferBindingType, BufferUsages, ColorTargetState, ColorWrites, CommandEncoder,
    CompareFunction, DepthBiasState, DepthStencilState, Device, FragmentState, FrontFace, MultisampleState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, PrimitiveState, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor, ShaderStages, StencilState,
    VertexState,
};

use crate::graphics::passes::{
    BindGroupCount, ColorAttachmentCount, DepthAttachmentCount, Drawer, ForwardRenderPassContext, RenderPassContext,
};
use crate::graphics::shader_compiler::ShaderCompiler;
use crate::graphics::{Buffer, Capabilities, GlobalContext, GroundEffectInstruction, Prepare, RenderInstruction};

const DRAWER_NAME: &str = "forward ground effect";
const INITIAL_INSTRUCTION_SIZE: usize = 64;

// Maximum vertices per instance: dome has 16*8*2*3 = 768 vertices.
// Decal uses only 6, the rest are degenerate.
const MAX_VERTICES_PER_INSTANCE: u32 = 768;

#[derive(Copy, Clone, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct InstanceData {
    // For decal: 4 corner world positions. For dome: position in corner0, radius/height in corner1.x/y.
    corner0: [f32; 4], // decal: upper_left (xyz, w=1), dome: position (xyz, w=0 unused)
    corner1: [f32; 4], // decal: upper_right (xyz, w=1), dome: (radius, height, 0, 0)
    corner2: [f32; 4], // decal: lower_left (xyz, w=1), dome: unused
    corner3: [f32; 4], // decal: lower_right (xyz, w=1), dome: unused
    color: [f32; 4],
    tip_color: [f32; 4],   // fire: secondary color for flame tips
    animation_timer: f32,
    opacity: f32,
    effect_type: u32,
    border_width: f32,      // decal only
    transparency: f32,      // decal only
    intensity: f32,         // fire only
    speed: f32,             // fire only
    _padding: f32,
}

pub(crate) struct ForwardGroundEffectDrawer {
    instance_data_buffer: Buffer<InstanceData>,
    bind_group_layout: BindGroupLayout,
    bind_group: BindGroup,
    pipeline: RenderPipeline,
    draw_count: usize,
    instance_data: Vec<InstanceData>,
}

impl Drawer<{ BindGroupCount::Two }, { ColorAttachmentCount::Three }, { DepthAttachmentCount::One }> for ForwardGroundEffectDrawer {
    type Context = ForwardRenderPassContext;
    type DrawData<'data> = &'data [GroundEffectInstruction];

    fn new(
        _capabilities: &Capabilities,
        device: &Device,
        _queue: &Queue,
        shader_compiler: &ShaderCompiler,
        global_context: &GlobalContext,
        render_pass_context: &Self::Context,
    ) -> Self {
        let shader_module = shader_compiler.create_shader_module("forward", "ground_effect");

        let instance_data_buffer = Buffer::with_capacity(
            device,
            format!("{DRAWER_NAME} instance data"),
            BufferUsages::COPY_DST | BufferUsages::STORAGE,
            (size_of::<InstanceData>() * INITIAL_INSTRUCTION_SIZE) as _,
        );

        let bind_group_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(DRAWER_NAME),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(size_of::<InstanceData>() as _),
                },
                count: None,
            }],
        });

        let bind_group = Self::create_bind_group(device, &bind_group_layout, &instance_data_buffer);

        let pass_bind_group_layouts = Self::Context::bind_group_layout(device);

        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(DRAWER_NAME),
            bind_group_layouts: &[
                Some(pass_bind_group_layouts[0]),
                Some(pass_bind_group_layouts[1]),
                Some(&bind_group_layout),
            ],
            immediate_size: 0,
        });

        let color_attachment_formats = render_pass_context.color_attachment_formats();

        // Transparent-only pipeline (WBOIT).
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(DRAWER_NAME),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &shader_module,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(FragmentState {
                module: &shader_module,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[
                    // Target 0: color - skip direct write for transparent.
                    Some(ColorTargetState {
                        format: color_attachment_formats[0],
                        blend: None,
                        write_mask: ColorWrites::empty(),
                    }),
                    // Target 1: accumulation (additive).
                    Some(ColorTargetState {
                        format: color_attachment_formats[1],
                        blend: Some(BlendState {
                            color: BlendComponent {
                                src_factor: BlendFactor::One,
                                dst_factor: BlendFactor::One,
                                operation: BlendOperation::Add,
                            },
                            alpha: BlendComponent {
                                src_factor: BlendFactor::One,
                                dst_factor: BlendFactor::One,
                                operation: BlendOperation::Add,
                            },
                        }),
                        write_mask: ColorWrites::ALL,
                    }),
                    // Target 2: revealage.
                    Some(ColorTargetState {
                        format: color_attachment_formats[2],
                        blend: Some(BlendState {
                            color: BlendComponent {
                                src_factor: BlendFactor::Zero,
                                dst_factor: BlendFactor::OneMinusSrc,
                                operation: BlendOperation::Add,
                            },
                            alpha: BlendComponent::default(),
                        }),
                        write_mask: ColorWrites::RED,
                    }),
                ],
            }),
            primitive: PrimitiveState {
                // No culling - both sides visible when camera is inside dome.
                cull_mode: None,
                front_face: FrontFace::Ccw,
                ..Default::default()
            },
            multisample: MultisampleState {
                count: global_context.msaa.sample_count(),
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: render_pass_context.depth_attachment_output_format()[0],
                // Transparent: do not write depth.
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Greater),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            cache: None,
            multiview_mask: None,
        });

        Self {
            instance_data_buffer,
            bind_group_layout,
            bind_group,
            pipeline,
            draw_count: 0,
            instance_data: Vec::default(),
        }
    }

    fn draw(&mut self, pass: &mut RenderPass<'_>, draw_data: Self::DrawData<'_>) {
        if self.draw_count == 0 || draw_data.is_empty() {
            return;
        }

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(2, &self.bind_group, &[]);
        pass.draw(0..MAX_VERTICES_PER_INSTANCE, 0..self.draw_count as u32);
    }
}

impl Prepare for ForwardGroundEffectDrawer {
    fn prepare(&mut self, device: &Device, instructions: &RenderInstruction) {
        self.draw_count = instructions.ground_effects.len();

        if self.draw_count == 0 {
            return;
        }

        self.instance_data.clear();

        for instruction in instructions.ground_effects.iter() {
            let instance = match instruction {
                GroundEffectInstruction::Decal {
                    upper_left,
                    upper_right,
                    lower_left,
                    lower_right,
                    color,
                    border_width,
                    transparency,
                    border_transparency,
                    animation_timer,
                    opacity,
                } => InstanceData {
                    corner0: [upper_left.x, upper_left.y, upper_left.z, 0.0],
                    corner1: [upper_right.x, upper_right.y, upper_right.z, 0.0],
                    corner2: [lower_left.x, lower_left.y, lower_left.z, 0.0],
                    corner3: [lower_right.x, lower_right.y, lower_right.z, 0.0],
                    color: [color.red, color.green, color.blue, color.alpha],
                    tip_color: [0.0; 4],
                    animation_timer: *animation_timer,
                    opacity: *opacity,
                    effect_type: 0,
                    border_width: *border_width,
                    transparency: *transparency,
                    intensity: 0.0,
                    speed: *border_transparency,
                    _padding: 0.0,
                },
                GroundEffectInstruction::Glow {
                    upper_left,
                    upper_right,
                    lower_left,
                    lower_right,
                    color,
                    tip_color,
                    height,
                    glow_opacity,
                    speed,
                    animation_timer,
                    opacity,
                } => InstanceData {
                    corner0: [upper_left.x, upper_left.y, upper_left.z, 0.0],
                    corner1: [upper_right.x, upper_right.y, upper_right.z, 0.0],
                    corner2: [lower_left.x, lower_left.y, lower_left.z, 0.0],
                    corner3: [lower_right.x, lower_right.y, lower_right.z, 0.0],
                    color: [color.red, color.green, color.blue, color.alpha],
                    tip_color: [tip_color.red, tip_color.green, tip_color.blue, tip_color.alpha],
                    animation_timer: *animation_timer,
                    opacity: *opacity,
                    effect_type: 2,
                    border_width: 0.0,
                    transparency: *glow_opacity,
                    intensity: *height,
                    speed: *speed,
                    _padding: 0.0,
                },
                GroundEffectInstruction::Dome {
                    position,
                    color,
                    radius,
                    height,
                    animation_timer,
                    opacity,
                } => InstanceData {
                    corner0: [position.x, position.y, position.z, 0.0],
                    corner1: [*radius, *height, 0.0, 0.0],
                    corner2: [0.0; 4],
                    corner3: [0.0; 4],
                    color: [color.red, color.green, color.blue, color.alpha],
                    tip_color: [0.0; 4],
                    animation_timer: *animation_timer,
                    opacity: *opacity,
                    effect_type: 1,
                    border_width: 0.0,
                    transparency: 0.0,
                    intensity: 0.0,
                    speed: 0.0,
                    _padding: 0.0,
                },
                // Billboard is rendered by a separate drawer.
                GroundEffectInstruction::Ring {
                    position,
                    color,
                    inner_radius,
                    outer_radius,
                    rotation_speed,
                    ring_opacity,
                    animation_timer,
                    opacity,
                } => InstanceData {
                    corner0: [position.x, position.y, position.z, 0.0],
                    corner1: [0.0; 4],
                    corner2: [0.0; 4],
                    corner3: [0.0; 4],
                    color: [color.red, color.green, color.blue, color.alpha],
                    tip_color: [0.0; 4],
                    animation_timer: *animation_timer,
                    opacity: *opacity,
                    effect_type: 3,
                    border_width: inner_radius / outer_radius, // inner as ratio of outer
                    transparency: *ring_opacity,
                    intensity: *outer_radius,
                    speed: *rotation_speed,
                    _padding: 0.0,
                },
                GroundEffectInstruction::Billboard { .. } => continue,
            };
            self.instance_data.push(instance);
        }

        if self.instance_data.len() > self.instance_data_buffer.count() as usize {
            self.instance_data_buffer.reserve(device, self.instance_data.len());
            self.bind_group = Self::create_bind_group(device, &self.bind_group_layout, &self.instance_data_buffer);
        }
    }

    fn upload(&mut self, device: &Device, staging_belt: &mut StagingBelt, command_encoder: &mut CommandEncoder) {
        self.instance_data_buffer
            .write(device, staging_belt, command_encoder, &self.instance_data);
    }
}

impl ForwardGroundEffectDrawer {
    fn create_bind_group(device: &Device, bind_group_layout: &BindGroupLayout, instance_data_buffer: &Buffer<InstanceData>) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(DRAWER_NAME),
            layout: bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: instance_data_buffer.as_entire_binding(),
            }],
        })
    }
}
