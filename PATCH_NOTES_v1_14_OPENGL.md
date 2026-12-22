# ReChord Desktop v1.14 OpenGL Crash-Hardening Patch

## What Was Patched
1. `src/ui/glass_renderer.rs`
   - Fixed the 60 Hz `quantized_tick` bug that bypassed `AMBIENT_DRIFT_INTERVAL_SECS` (0.16s).
   - Pre-allocated fixed-capacity Tier-0 and Tier-1 FBOs with UV scaling to eliminate mid-resize texture churn.
   - Added `SAMPLE_BUFFERS == 0` and framebuffer-completeness checks before `glBlitFramebuffer`, plus single-capture-per-frame deduplication.
   - Added a 2-slot `GLsync` frame fence ring (`FrameFenceRing`) to prevent WDDM queue buildup and TDR timeouts.
   - Added `invalidate_album_texture()` and safe GL state restoration.
2. `src/ui/vinyl_renderer.rs`
   - Added mipmapping (`LINEAR_MIPMAP_LINEAR`), `UNPACK_ALIGNMENT = 1`, and clean texture unbinding in `upload_rgba_to_gl_texture`.
   - Added `VinylEngine::destroy()` and guarded `VinylGlShader::paint` against post-teardown draws.
3. `src/main.rs`
   - Enabled `HardwareAcceleration::Preferred`, zero depth/stencil buffers, and optional `KHR_debug` error logging (`RECHORD_GL_DEBUG=1`).
   - Invalidated `GlassRenderer` cache before replacing `album_gl_tex`.
   - Capped `library_cover_tex` (256) and throttled burst cover uploads to 4/frame.
   - Completed GL resource cleanup in `on_exit`, added zero-size viewport guards, tightened P-state-safe repaint intervals, and enqueued the end-of-frame `GLsync` fence.
