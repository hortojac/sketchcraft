# Photoreal renderer (built in)

A path tracer in `core/`, no Blender or plugins: works in the app, headless
and over MCP.

## R1: core path tracer (done)
- Triangles from the model (components and textures included), a BVH (SAH, binned)
- Physically based materials: diffuse, rough / smooth specular (GGX), metal, glass, emission
- Sun (soft, with angular size) + sky dome; next-event estimation toward the sun
- Unidirectional path tracing, Russian roulette, ~6 bounces
- Multithreaded tiles; progressive (samples accumulate)

## R2: clean images fast (done)
- Albedo + normal buffers; a learned denoiser guided by them: the small U-Net of Intel Open Image Denoise (Apache 2.0 weights), run by `core/src/denoise/`
- On the graphics card where there is one (Metal, DirectX 12 or Vulkan through wgpu; `core/src/pt/gpu.rs` and `gpu.wgsl`):
  the same tracer, used only after the card has drawn a small scene the way the processor does. `SKETCHCRAFT_GPU=0` turns
  it off. A change to `Scene::trace` goes into `gpu.wgsl` too; a test compares the two on a machine with a card
- Filmic (ACES) tone mapping, exposure

## R3: in the app (render window done; progressive + batch next)
- Photoreal render window that refines while you watch; Preview / Final
- Sun from the model's location + time of day; render saved views in a batch

## R4: materials
- Roughness, metalness, glass, glow per material; textures
- Smart defaults: names with glass / window are glass, metal / steel / chrome are metal

## R5: quality
- Depth of field, portals for interiors, bloom, white balance
