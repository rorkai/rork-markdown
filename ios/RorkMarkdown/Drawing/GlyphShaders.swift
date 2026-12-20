import Foundation
package import Metal

/// The Metal shaders that draw glyph quads from atlas pages and filled rectangles.
///
/// The package carries the shaders as source and as libraries that `make shaders` compiled from
/// it for iOS devices and the simulator, in Swift files, so an app that adds the package needs
/// neither the Metal Toolchain nor a resource bundle. Loading a compiled library skips the
/// compiler's front end at run time.
package enum GlyphShaders {
    /// The Metal Shading Language source of the glyph shaders.
    ///
    /// Each instance is one quad. Its frame and its texture frame are in pixels, with the origin at
    /// the top left. A gray page holds coverage in its red channel, which the fragment function
    /// multiplies by the quad's color. A color page holds premultiplied BGRA, which the fragment
    /// function scales by the color's alpha. A rectangle's texture frame holds its left, top,
    /// right and bottom edges in pixels instead, and its fragment function covers each pixel as
    /// Core Graphics fills a rectangle. Core Graphics rounds the edges to 1/256 of a pixel,
    /// counts the area inside them in steps of 1/256 and stores one level less. That matched it
    /// within a level for each of the 66,049 ways that two edges on that grid cut a pixel, while
    /// the exact area drew a pixel where two struck runs meet 3 levels away from the tiles
    /// (macOS 27 and the iOS 27.2 simulator, 2026-12-20). All three write premultiplied color
    /// for source-over blending.
    package static let source = """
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
            float4 edges = rint(input.edges * 256.0) / 256.0;
            float2 low = max(input.position.xy - 0.5, edges.xy);
            float2 high = min(input.position.xy + 0.5, edges.zw);
            float2 covered = clamp(high - low, 0.0, 1.0);
            float area = max(floor(covered.x * covered.y * 256.0) - 1.0, 0.0) / 255.0;
            float coverage = area * input.color.a;
            return float4(input.color.rgb * coverage, coverage);
        }
        """

    /// The states that the renderer sets on the host's encoder.
    ///
    /// Both pipelines are built for the same attachment pixel formats and sample count, so one
    /// render pass can draw with either of them.
    struct Pipelines {
        /// The pipeline that draws glyph quads from an atlas page.
        let glyphs: any MTLRenderPipelineState

        /// The pipeline that fills rectangles.
        let rectangles: any MTLRenderPipelineState

        /// A state that passes every fragment and writes neither depth nor stencil values.
        let depthStencilState: any MTLDepthStencilState
    }

    /// The error that `makePipelines` throws if the device returns no depth and stencil state.
    struct DepthStencilStateUnavailable: Error {}

    /// Returns the library that `make shaders` compiled for the platform, or `nil` if the device
    /// does not load it.
    ///
    /// - Parameter device: The device that loads the library.
    /// - Returns: The library, or `nil` in Mac Catalyst, which has no compiled library.
    package static func compiledLibrary(device: any MTLDevice) -> (any MTLLibrary)? {
        #if targetEnvironment(macCatalyst)
            return nil
        #else
            #if targetEnvironment(simulator)
                let text = simulatorLibrary
            #else
                let text = deviceLibrary
            #endif
            guard let data = Data(base64Encoded: text, options: .ignoreUnknownCharacters) else {
                return nil
            }
            return data.withUnsafeBytes { bytes in
                try? device.makeLibrary(data: DispatchData(bytes: bytes))
            }
        #endif
    }

    /// Returns the compiled library of the platform, or compiles ``source`` if the device does
    /// not load it.
    private static func makeLibrary(device: any MTLDevice) async throws -> any MTLLibrary {
        if let library = compiledLibrary(device: device) {
            return library
        }
        return try await device.makeLibrary(source: source, options: nil)
    }

    /// Builds the pipelines that draw glyph quads and rectangles from the shaders.
    ///
    /// - Parameters:
    ///   - device: The device that compiles the shaders and owns the pipelines.
    ///   - colorPixelFormat: The pixel format of the render pass's color attachment.
    ///   - depthAttachmentPixelFormat: The pixel format of the render pass's depth attachment, or
    ///     `invalid` if it has none.
    ///   - stencilAttachmentPixelFormat: The pixel format of the render pass's stencil
    ///     attachment, or `invalid` if it has none.
    ///   - sampleCount: The number of samples for each pixel of the render pass's attachments.
    /// - Returns: The two pipelines, which blend premultiplied color over the color attachment,
    ///   and a depth and stencil state that leaves the other attachments unchanged.
    /// - Throws: The error from Metal if the source does not compile or a pipeline cannot be
    ///   built for the pixel formats and sample count, or ``DepthStencilStateUnavailable`` if the
    ///   device returns no depth and stencil state.
    static func makePipelines(
        device: any MTLDevice,
        colorPixelFormat: MTLPixelFormat,
        depthAttachmentPixelFormat: MTLPixelFormat,
        stencilAttachmentPixelFormat: MTLPixelFormat,
        sampleCount: Int
    ) async throws -> Pipelines {
        let library = try await makeLibrary(device: device)
        let descriptor = MTLRenderPipelineDescriptor()
        descriptor.vertexFunction = library.makeFunction(name: "glyphVertex")
        descriptor.rasterSampleCount = sampleCount
        descriptor.depthAttachmentPixelFormat = depthAttachmentPixelFormat
        descriptor.stencilAttachmentPixelFormat = stencilAttachmentPixelFormat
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
}
