const SOFTWARE_RENDERER = /swiftshader|llvmpipe|softpipe|software|basic render/i;

/**
 * Returns true when WebView2 is rendering without GPU acceleration (for
 * example because the RTSS workaround passed --disable-gpu, or a VM/remote
 * session is active). CSS uses this to skip effects that are very expensive
 * in software compositing.
 */
export function isSoftwareRendering(): boolean {
  try {
    const canvas = document.createElement("canvas");
    const gl = canvas.getContext("webgl", { failIfMajorPerformanceCaveat: true });
    if (!gl) return true;
    const debugInfo = gl.getExtension("WEBGL_debug_renderer_info");
    const renderer = String(
      gl.getParameter(debugInfo ? debugInfo.UNMASKED_RENDERER_WEBGL : gl.RENDERER),
    );
    gl.getExtension("WEBGL_lose_context")?.loseContext();
    return SOFTWARE_RENDERER.test(renderer);
  } catch {
    return false;
  }
}

/** Flag the document before first render so software-mode CSS applies immediately. */
export function applyRenderingMode(): void {
  document.documentElement.dataset.rendering = isSoftwareRendering() ? "software" : "hardware";
}
