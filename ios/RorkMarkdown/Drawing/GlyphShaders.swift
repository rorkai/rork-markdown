import Metal

/// The Metal shaders that draw glyph quads from atlas pages and filled rectangles.
///
/// The package carries the shaders as source and compiles them at run time, so an app that adds
/// the package does not need the Metal Toolchain.
enum GlyphShaders {
    /// The Metal Shading Language source of the glyph shaders.
    ///
    /// Each instance is one quad. Its frame and its texture frame are in pixels, with the origin at
    /// the top left. A gray page holds coverage in its red channel, which the fragment function
    /// multiplies by the quad's color. A color page holds premultiplied BGRA, which the fragment
    /// function scales by the color's alpha. A rectangle's texture frame holds its left, top,
    /// right and bottom edges in pixels instead, and its fragment function covers each pixel by
    /// the area of the pixel inside those edges. All three write premultiplied color for
    /// source-over blending.
    static let source = """
        #include <metal_stdlib>
        using namespace metal;

        struct GlyphQuad {
            float4 frame;
            float4 textureFrame;
            float4 color;
            uint isColor;
        };

        struct GlyphFragment {
            float4 position [[position]];
            float2 texturePoint;
            float4 color;
            uint isColor [[flat]];
            float4 edges [[flat]];
        };

        vertex GlyphFragment glyphVertex(
            uint vertexID [[vertex_id]],
            uint instanceID [[instance_id]],
            const device GlyphQuad *quads [[buffer(0)]],
            constant float2 &viewportSize [[buffer(1)]]
        ) {
            GlyphQuad quad = quads[instanceID];
            float2 corner = float2(vertexID & 1, vertexID >> 1);
            float2 point = quad.frame.xy + corner * quad.frame.zw;
            GlyphFragment output;
            output.position = float4(
                point.x / viewportSize.x * 2 - 1,
                1 - point.y / viewportSize.y * 2,
                0,
                1
            );
            output.texturePoint = quad.textureFrame.xy + corner * quad.textureFrame.zw;
            output.color = quad.color;
            output.isColor = quad.isColor;
            output.edges = quad.textureFrame;
            return output;
        }

        fragment float4 glyphFragment(
            GlyphFragment input [[stage_in]],
            texture2d<float> page [[texture(0)]]
        ) {
            constexpr sampler pixels(coord::pixel, filter::nearest, address::clamp_to_zero);
            float4 sample = page.sample(pixels, input.texturePoint);
            if (input.isColor != 0) {
                return sample * input.color.a;
            }
            float coverage = sample.r * input.color.a;
            return float4(input.color.rgb * coverage, coverage);
        }

        fragment float4 rectangleFragment(GlyphFragment input [[stage_in]]) {
            float2 low = max(input.position.xy - 0.5, input.edges.xy);
            float2 high = min(input.position.xy + 0.5, input.edges.zw);
            float2 covered = clamp(high - low, 0.0, 1.0);
            float coverage = covered.x * covered.y * input.color.a;
            return float4(input.color.rgb * coverage, coverage);
        }
        """

    /// The pipelines that draw glyph quads and rectangles, and the depth and stencil state they
    /// draw with.
    struct Pipelines {
        /// The pipeline that draws glyph quads from an atlas page.
        let glyphs: any MTLRenderPipelineState

        /// The pipeline that fills rectangles.
        let rectangles: any MTLRenderPipelineState

        /// A state that passes every fragment and writes neither depth nor stencil values.
        let depthStencilState: any MTLDepthStencilState
    }

    /// The error that ``makePipelines(device:colorPixelFormat:depthStencilPixelFormat:sampleCount:)``
    /// throws if the device returns no depth and stencil state.
    struct DepthStencilStateUnavailable: Error {}

    /// Compiles the shaders and builds the pipelines that draw glyph quads and rectangles.
    ///
    /// - Parameters:
    ///   - device: The device that compiles the shaders and owns the pipelines.
    ///   - colorPixelFormat: The pixel format of the render pass's color attachment.
    ///   - depthStencilPixelFormat: The pixel format of the render pass's depth and stencil
    ///     attachments, or `invalid` if it has neither.
    ///   - sampleCount: The number of samples for each pixel of the render pass's attachments.
    /// - Returns: The two pipelines, which blend premultiplied color over the color attachment,
    ///   and a depth and stencil state that leaves the other attachments unchanged.
    /// - Throws: The error from Metal if the source does not compile or a pipeline cannot be
    ///   built for the pixel formats and sample count.
    static func makePipelines(
        device: any MTLDevice,
        colorPixelFormat: MTLPixelFormat,
        depthStencilPixelFormat: MTLPixelFormat,
        sampleCount: Int
    ) async throws -> Pipelines {
        let library = try await device.makeLibrary(source: source, options: nil)
        let descriptor = MTLRenderPipelineDescriptor()
        descriptor.vertexFunction = library.makeFunction(name: "glyphVertex")
        descriptor.rasterSampleCount = sampleCount
        if depthFormats.contains(depthStencilPixelFormat) {
            descriptor.depthAttachmentPixelFormat = depthStencilPixelFormat
        }
        if stencilFormats.contains(depthStencilPixelFormat) {
            descriptor.stencilAttachmentPixelFormat = depthStencilPixelFormat
        }
        let attachment = descriptor.colorAttachments[0]
        attachment?.pixelFormat = colorPixelFormat
        attachment?.isBlendingEnabled = true
        attachment?.rgbBlendOperation = .add
        attachment?.alphaBlendOperation = .add
        attachment?.sourceRGBBlendFactor = .one
        attachment?.sourceAlphaBlendFactor = .one
        attachment?.destinationRGBBlendFactor = .oneMinusSourceAlpha
        attachment?.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        descriptor.fragmentFunction = library.makeFunction(name: "glyphFragment")
        let glyphs = try await device.makeRenderPipelineState(descriptor: descriptor)
        descriptor.fragmentFunction = library.makeFunction(name: "rectangleFragment")
        let rectangles = try await device.makeRenderPipelineState(descriptor: descriptor)
        let depthStencilDescriptor = MTLDepthStencilDescriptor()
        depthStencilDescriptor.depthCompareFunction = .always
        depthStencilDescriptor.isDepthWriteEnabled = false
        guard
            let depthStencilState = device.makeDepthStencilState(descriptor: depthStencilDescriptor)
        else {
            throw DepthStencilStateUnavailable()
        }
        return Pipelines(
            glyphs: glyphs,
            rectangles: rectangles,
            depthStencilState: depthStencilState
        )
    }

    /// The pixel formats with a depth component.
    private static let depthFormats: Set<MTLPixelFormat> = [
        .depth16Unorm, .depth32Float, .depth32Float_stencil8,
    ]

    /// The pixel formats with a stencil component.
    private static let stencilFormats: Set<MTLPixelFormat> = [.stencil8, .depth32Float_stencil8]
}
