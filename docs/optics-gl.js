/**
 * Zero (零) — Real-Time WebGL2 Spatial Optics & Liquid Glass Engine
 * Powers:
 *  1) AmbientPrismField: fluid iridescent caustics backdrop reacting to pointer inertia & theme polarity
 *  2) LiquidGlassBench: interactive physical SDF meniscus refraction, RGB chromatic dispersion & mip frost bench
 */

(function (global) {
  'use strict';

  const FULLSCREEN_VS = `#version 300 es
  precision highp float;
  const vec2 POS[3] = vec2[3](vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
  out vec2 vUv;
  void main() {
    vec2 p = POS[gl_VertexID];
    vUv = p * 0.5 + 0.5;
    gl_Position = vec4(p, 0.0, 1.0);
  }`;

  const AMBIENT_FS = `#version 300 es
  precision highp float;
  in vec2 vUv;
  out vec4 fragColor;

  uniform vec2 uRes;
  uniform float uTime;
  uniform vec2 uPointer;
  uniform float uLightMode;

  mat2 rot(float a) {
    float c = cos(a), s = sin(a);
    return mat2(c, -s, s, c);
  }

  float hash(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
  }

  float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash(i);
    float b = hash(i + vec2(1.0, 0.0));
    float c = hash(i + vec2(0.0, 1.0));
    float d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
  }

  float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.52;
    mat2 m = rot(0.46);
    for (int i = 0; i < 4; i++) {
      v += a * noise(p);
      p = m * p * 2.03 + vec2(13.1, 7.7);
      a *= 0.5;
    }
    return v;
  }

  void main() {
    vec2 aspect = vec2(uRes.x / max(uRes.y, 1.0), 1.0);
    vec2 uv = (vUv - 0.5) * aspect;
    vec2 ptr = (uPointer - 0.5) * aspect;

    float dPtr = length(uv - ptr);
    vec2 warpDir = (uv - ptr) / max(dPtr + 0.32, 0.32);
    vec2 p = uv * 1.45 - warpDir * exp(-dPtr * 2.3) * 0.16;

    float t = uTime * 0.16;
    float f1 = fbm(p + vec2(t, -t * 0.65));
    float f2 = fbm(p * 1.65 + vec2(f1 * 1.5 - t * 0.5, f1 * 1.2 + t * 0.4));
    float caustic = pow(clamp(1.0 - abs(f2 - 0.52) * 3.1, 0.0, 1.0), 2.4);

    // Dark spatial titanium-indigo palette
    vec3 darkBase = mix(vec3(0.031, 0.043, 0.082), vec3(0.058, 0.078, 0.145), vUv.y);
    vec3 cCyan = vec3(0.22, 0.74, 0.97);
    vec3 cIndigo = vec3(0.48, 0.44, 0.98);
    vec3 cRose = vec3(0.95, 0.43, 0.71);
    vec3 prism = mix(cCyan, cIndigo, smoothstep(0.2, 0.85, f1));
    prism = mix(prism, cRose, smoothstep(0.45, 0.92, f2) * 0.55);

    float ptrGlow = exp(-dPtr * 2.15) * 0.24;
    vec3 darkCol = darkBase
      + prism * (0.14 * f2 + 0.22 * caustic)
      + mix(cCyan, cIndigo, vUv.x) * ptrGlow;

    // Editorial Ceramic Daylight palette
    vec3 lightBase = mix(vec3(0.953, 0.967, 0.992), vec3(0.978, 0.984, 0.998), vUv.y);
    vec3 lCyan = vec3(0.56, 0.84, 0.99);
    vec3 lViolet = vec3(0.75, 0.74, 0.99);
    vec3 lPeach = vec3(0.98, 0.78, 0.88);
    vec3 lTint = mix(lCyan, lViolet, smoothstep(0.25, 0.8, f1));
    lTint = mix(lTint, lPeach, smoothstep(0.5, 0.9, f2) * 0.55);

    vec3 lightCol = mix(lightBase, lTint, 0.16 * f2 + 0.18 * caustic + ptrGlow * 0.42);

    vec3 col = mix(darkCol, lightCol, uLightMode);

    // Subtle filmic radial depth without harsh vignette
    float rad = length(uv);
    col *= mix(1.0 - smoothstep(0.72, 1.58, rad) * 0.28, 1.0 - smoothstep(0.85, 1.65, rad) * 0.04, uLightMode);
    fragColor = vec4(col, 1.0);
  }`;

  const BENCH_FS = `#version 300 es
  precision highp float;
  in vec2 vUv;
  out vec4 fragColor;

  uniform vec2 uRes;
  uniform float uTime;
  uniform vec2 uLensPos;      // normalized 0..1
  uniform vec2 uLensSize;     // normalized width, height
  uniform float uRefraction;  // 0..1
  uniform float uDispersion;  // 0..1
  uniform float uFrost;       // 0..1
  uniform float uTint;        // 0..1
  uniform int uPreset;        // 0=silk, 1=ocean, 2=aurora, 3=corona, 4=ceramic
  uniform float uLightMode;

  mat2 rot(float a) {
    float c = cos(a), s = sin(a);
    return mat2(c, -s, s, c);
  }

  float sdRoundBox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
  }

  // Procedural optical backdrop with fine high-frequency bands & vibrant spectrum orbs
  // so meniscus refraction, RGB chromatic dispersion, and frost blur read vividly.
  vec3 sampleScene(vec2 uv, float t, int preset) {
    vec2 aspect = vec2(uRes.x / max(uRes.y, 1.0), 1.0);
    vec2 p = (uv - 0.5) * aspect;

    vec3 col;
    if (preset == 0) {
      // 紫曜丝绸 (Amethyst Silk)
      vec2 q = p * rot(0.28);
      float w1 = sin(q.x * 5.2 + t * 0.9 + sin(q.y * 4.0 - t * 0.6) * 1.4);
      float w2 = cos(q.y * 6.5 - t * 0.7 + cos(q.x * 3.8 + t * 0.5) * 1.3);
      float ribbon = smoothstep(-0.3, 0.9, w1 * 0.55 + w2 * 0.45);
      col = mix(vec3(0.07, 0.05, 0.16), vec3(0.37, 0.22, 0.86), ribbon);
      col = mix(col, vec3(0.95, 0.42, 0.78), pow(max(0.0, w1 * w2), 2.0) * 0.85);
      col += vec3(0.22, 0.82, 0.98) * exp(-length(p - vec2(0.32 * cos(t * 0.5), 0.18 * sin(t * 0.6))) * 3.2) * 0.95;
    } else if (preset == 1) {
      // 晴海流光 (Cyan Ocean)
      float w1 = sin(p.x * 6.0 - t * 1.1 + cos(p.y * 5.0 + t * 0.7));
      float w2 = sin((p.x + p.y) * 7.5 + t * 0.8);
      col = mix(vec3(0.03, 0.11, 0.22), vec3(0.06, 0.56, 0.86), 0.5 + 0.5 * w1);
      col = mix(col, vec3(0.38, 0.96, 0.88), smoothstep(0.25, 0.95, w2) * 0.72);
      col += vec3(0.99, 0.85, 0.45) * exp(-length(p - vec2(-0.35, 0.18 * cos(t * 0.5))) * 3.4) * 0.75;
    } else if (preset == 2) {
      // 极夜光幕 (Polar Aurora)
      float curtain = sin(p.x * 7.2 + sin(p.y * 3.5 - t * 0.6) * 1.8 + t * 0.7);
      float glow = exp(-abs(p.y - curtain * 0.16) * 4.5);
      col = mix(vec3(0.03, 0.05, 0.11), vec3(0.08, 0.86, 0.64), glow);
      col += vec3(0.55, 0.34, 0.98) * exp(-abs(p.y + 0.14 - cos(p.x * 5.0 - t * 0.8) * 0.12) * 5.2) * 0.85;
      col += vec3(0.98, 0.44, 0.66) * exp(-length(p - vec2(0.28, -0.12)) * 3.8) * 0.55;
    } else if (preset == 3) {
      // 曜金日冕 (Solar Corona)
      float r = length(p);
      float ang = atan(p.y, p.x);
      float rays = 0.5 + 0.5 * sin(ang * 9.0 + t * 0.8 + sin(r * 10.0 - t));
      float ring = exp(-abs(r - 0.28) * 9.5);
      col = mix(vec3(0.08, 0.04, 0.07), vec3(0.95, 0.45, 0.14), ring * (0.7 + 0.5 * rays));
      col += vec3(1.0, 0.84, 0.36) * exp(-abs(r - 0.26) * 18.0) * 0.9;
      col += vec3(0.58, 0.22, 0.92) * exp(-length(p - vec2(-0.42, -0.18)) * 2.8) * 0.65;
    } else {
      // 陶瓷明光 (Ceramic Daylight Studio)
      float w1 = sin(p.x * 5.5 + t * 0.65 + cos(p.y * 4.5 - t * 0.4));
      col = mix(vec3(0.92, 0.95, 0.99), vec3(0.76, 0.86, 0.99), 0.5 + 0.5 * w1);
      col = mix(col, vec3(0.98, 0.78, 0.88), exp(-length(p - vec2(0.28, 0.14)) * 2.4) * 0.78);
      col = mix(col, vec3(0.56, 0.90, 0.84), exp(-length(p - vec2(-0.32, -0.16)) * 2.6) * 0.72);
    }

    // Crisp optical calibration rings & spectral stripes to showcase refraction & dispersion unmistakably
    float ring1 = smoothstep(0.011, 0.002, abs(length(p - vec2(-0.32, 0.0)) - 0.21));
    float ring2 = smoothstep(0.011, 0.002, abs(length(p - vec2(0.32, 0.0)) - 0.21));
    float diagStripes = smoothstep(0.86, 0.96, sin((p.x * 16.0 - p.y * 10.0) + t * 0.5));
    float crossBars = smoothstep(0.93, 0.985, cos(p.y * 28.0));

    vec3 ink = (preset == 4) ? vec3(0.11, 0.16, 0.30) : vec3(1.0);
    col = mix(col, ink, (ring1 + ring2) * 0.28 + diagStripes * 0.12 + crossBars * 0.09);

    // Three high-contrast RGB spectral bars across center horizon
    float barY = abs(p.y + 0.02);
    if (barY < 0.016 && abs(p.x) < 0.58) {
      float seg = fract((p.x + 0.58) * 4.3);
      vec3 spec = (seg < 0.33) ? vec3(0.22, 0.84, 1.0) : ((seg < 0.66) ? vec3(0.66, 0.45, 1.0) : vec3(1.0, 0.42, 0.68));
      col = mix(col, spec, 0.72);
    }

    return clamp(col, 0.0, 1.0);
  }

  vec3 sampleBlurred(vec2 uv, float t, int preset, float radius) {
    if (radius < 0.0006) {
      return sampleScene(uv, t, preset);
    }
    vec3 acc = sampleScene(uv, t, preset) * 0.22;
    float wSum = 0.22;
    const float GOLDEN = 2.3999632;
    for (int i = 1; i <= 12; i++) {
      float fi = float(i);
      float r = radius * sqrt(fi / 12.0);
      float ang = fi * GOLDEN;
      vec2 off = vec2(cos(ang), sin(ang)) * r;
      float w = 1.0 - fi / 15.0;
      acc += sampleScene(uv + off, t, preset) * w;
      wSum += w;
    }
    return acc / wSum;
  }

  void main() {
    vec2 aspect = vec2(uRes.x / max(uRes.y, 1.0), 1.0);
    vec3 bg = sampleScene(vUv, uTime, uPreset);

    // Lens SDF in aspect-corrected space
    vec2 p = (vUv - uLensPos) * aspect;
    vec2 halfSize = uLensSize * 0.5 * aspect;
    float rad = min(halfSize.x, halfSize.y) * 0.34;
    float d = sdRoundBox(p, halfSize, rad);

    // Soft cast shadow beneath floating glass lens
    float shadowD = sdRoundBox(p - vec2(0.0, -0.022), halfSize * 1.01, rad);
    float shadow = exp(-max(shadowD, 0.0) * 18.0) * (1.0 - smoothstep(-0.004, 0.004, d));
    bg *= (1.0 - shadow * mix(0.42, 0.16, uLightMode));

    float aa = 1.6 / max(uRes.y, 1.0);
    float inside = 1.0 - smoothstep(-aa, aa, d);

    if (inside > 0.001) {
      // Analytical finite-difference normal near the curved bevel meniscus
      float eps = 0.0025;
      vec2 grad = vec2(
        sdRoundBox(p + vec2(eps, 0.0), halfSize, rad) - sdRoundBox(p - vec2(eps, 0.0), halfSize, rad),
        sdRoundBox(p + vec2(0.0, eps), halfSize, rad) - sdRoundBox(p - vec2(0.0, eps), halfSize, rad)
      );
      vec2 n = normalize(grad + vec2(1e-5));

      // Meniscus thickness profile: flat crystal-clear center, strongly curved glass rim
      float edgeDist = clamp(-d / max(min(halfSize.x, halfSize.y) * 0.36, 0.01), 0.0, 1.0);
      float meniscus = pow(1.0 - edgeDist, 2.35);

      // Physical refraction + subtle barrel convexity
      vec2 centerPull = (p / max(halfSize, vec2(0.01))) * 0.012 * uRefraction;
      vec2 refrBase = (-n * meniscus * 0.095 * uRefraction - centerPull) / aspect;

      // Chromatic dispersion splits R, G, B wavelengths along refraction normal
      float dispAmt = meniscus * 0.026 * uDispersion;
      vec2 dispOff = (n * dispAmt) / aspect;

      float blurRad = uFrost * 0.032;
      float rCh = sampleBlurred(vUv + refrBase + dispOff, uTime, uPreset, blurRad).r;
      float gCh = sampleBlurred(vUv + refrBase, uTime, uPreset, blurRad).g;
      float bCh = sampleBlurred(vUv + refrBase - dispOff, uTime, uPreset, blurRad).b;
      vec3 refrCol = vec3(rCh, gCh, bCh);

      // Adaptive tint glaze (BT.709-like light/dark balance)
      vec3 tintTarget = (uPreset == 4) ? vec3(1.0, 1.0, 1.0) : vec3(0.09, 0.13, 0.24);
      vec3 glassCol = mix(refrCol, tintTarget, uTint * 0.42);

      // Fresnel rim light & specular highlight along top-left glass bevel
      vec2 lightDir = normalize(vec2(-0.62, 0.78));
      float spec = pow(max(0.0, dot(n, lightDir)), 5.0) * meniscus;
      float rimLine = smoothstep(0.014, 0.001, abs(d)) * 0.65;
      float innerPrism = smoothstep(0.045, 0.002, -d) * uDispersion * 0.32;
      vec3 rimCol = vec3(0.76, 0.90, 1.0) * (spec * 0.82 + rimLine * 0.55)
                  + vec3(0.35, 0.85, 1.0) * innerPrism * max(0.0, -n.x)
                  + vec3(1.0, 0.46, 0.78) * innerPrism * max(0.0, n.x);

      glassCol += rimCol;
      bg = mix(bg, clamp(glassCol, 0.0, 1.0), inside);
    }

    fragColor = vec4(bg, 1.0);
  }`;

  function compileShader(gl, type, src) {
    const sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      gl.deleteShader(sh);
      return null;
    }
    return sh;
  }

  function createProgram(gl, vsSrc, fsSrc) {
    const vs = compileShader(gl, gl.VERTEX_SHADER, vsSrc);
    const fs = compileShader(gl, gl.FRAGMENT_SHADER, fsSrc);
    if (!vs || !fs) return null;
    const prog = gl.createProgram();
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      gl.deleteProgram(prog);
      return null;
    }
    return prog;
  }

  class AmbientPrismField {
    constructor(canvas) {
      this.canvas = canvas;
      this.gl = canvas ? canvas.getContext('webgl2', { antialias: false, alpha: false, powerPreference: 'low-power' }) : null;
      this.ptr = { x: 0.5, y: 0.4, tx: 0.5, ty: 0.4 };
      this.lightMode = 0;
      this.targetLight = 0;
      this.running = true;
      this.startTime = performance.now();

      if (this.gl) {
        this.prog = createProgram(this.gl, FULLSCREEN_VS, AMBIENT_FS);
        if (this.prog) {
          this.uRes = this.gl.getUniformLocation(this.prog, 'uRes');
          this.uTime = this.gl.getUniformLocation(this.prog, 'uTime');
          this.uPointer = this.gl.getUniformLocation(this.prog, 'uPointer');
          this.uLightMode = this.gl.getUniformLocation(this.prog, 'uLightMode');
          this.vao = this.gl.createVertexArray();
        } else {
          this.gl = null;
        }
      }

      this.resize();
      window.addEventListener('resize', () => this.resize(), { passive: true });
      window.addEventListener('pointermove', (e) => {
        this.ptr.tx = e.clientX / Math.max(window.innerWidth, 1);
        this.ptr.ty = 1.0 - e.clientY / Math.max(window.innerHeight, 1);
      }, { passive: true });
      document.addEventListener('visibilitychange', () => {
        this.running = !document.hidden;
        if (this.running) this.loop();
      });

      this.loop();
    }

    setTheme(isLight) {
      this.targetLight = isLight ? 1 : 0;
    }

    resize() {
      if (!this.canvas) return;
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      const w = Math.max(1, Math.floor(window.innerWidth * dpr * 0.65));
      const h = Math.max(1, Math.floor(window.innerHeight * dpr * 0.65));
      if (this.canvas.width !== w || this.canvas.height !== h) {
        this.canvas.width = w;
        this.canvas.height = h;
      }
    }

    loop() {
      if (!this.running) return;
      this.ptr.x += (this.ptr.tx - this.ptr.x) * 0.06;
      this.ptr.y += (this.ptr.ty - this.ptr.y) * 0.06;
      this.lightMode += (this.targetLight - this.lightMode) * 0.09;

      if (this.gl && this.prog) {
        const gl = this.gl;
        gl.viewport(0, 0, this.canvas.width, this.canvas.height);
        gl.useProgram(this.prog);
        gl.bindVertexArray(this.vao);
        gl.uniform2f(this.uRes, this.canvas.width, this.canvas.height);
        gl.uniform1f(this.uTime, (performance.now() - this.startTime) * 0.001);
        gl.uniform2f(this.uPointer, this.ptr.x, this.ptr.y);
        gl.uniform1f(this.uLightMode, this.lightMode);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
      } else if (this.canvas) {
        this.renderFallback2D();
      }
      requestAnimationFrame(() => this.loop());
    }

    renderFallback2D() {
      const ctx = this.canvas.getContext('2d');
      if (!ctx) return;
      const w = this.canvas.width, h = this.canvas.height;
      const g = ctx.createRadialGradient(
        w * this.ptr.x, h * (1 - this.ptr.y), w * 0.05,
        w * 0.5, h * 0.5, w * 0.85
      );
      if (this.targetLight > 0.5) {
        g.addColorStop(0, '#dbeafe');
        g.addColorStop(0.5, '#f4f7fc');
        g.addColorStop(1, '#ede9fe');
      } else {
        g.addColorStop(0, '#172554');
        g.addColorStop(0.5, '#0b1020');
        g.addColorStop(1, '#070a14');
      }
      ctx.fillStyle = g;
      ctx.fillRect(0, 0, w, h);
    }
  }

  class LiquidGlassBench {
    constructor(canvas) {
      this.canvas = canvas;
      this.gl = canvas ? canvas.getContext('webgl2', { antialias: true, alpha: false, powerPreference: 'high-performance' }) : null;
      this.visible = true;
      this.startTime = performance.now();
      this.state = {
        lensX: 0.5,
        lensY: 0.5,
        targetX: 0.5,
        targetY: 0.5,
        refraction: 0.68,
        dispersion: 0.65,
        frost: 0.0,
        tint: 0.12,
        preset: 0,
        lightMode: 0
      };

      if (this.gl) {
        this.prog = createProgram(this.gl, FULLSCREEN_VS, BENCH_FS);
        if (this.prog) {
          this.u = {
            res: this.gl.getUniformLocation(this.prog, 'uRes'),
            time: this.gl.getUniformLocation(this.prog, 'uTime'),
            lensPos: this.gl.getUniformLocation(this.prog, 'uLensPos'),
            lensSize: this.gl.getUniformLocation(this.prog, 'uLensSize'),
            refraction: this.gl.getUniformLocation(this.prog, 'uRefraction'),
            dispersion: this.gl.getUniformLocation(this.prog, 'uDispersion'),
            frost: this.gl.getUniformLocation(this.prog, 'uFrost'),
            tint: this.gl.getUniformLocation(this.prog, 'uTint'),
            preset: this.gl.getUniformLocation(this.prog, 'uPreset'),
            lightMode: this.gl.getUniformLocation(this.prog, 'uLightMode')
          };
          this.vao = this.gl.createVertexArray();
        } else {
          this.gl = null;
        }
      }

      if (this.canvas && typeof IntersectionObserver !== 'undefined') {
        const io = new IntersectionObserver((entries) => {
          this.visible = entries[0]?.isIntersecting ?? true;
          if (this.visible && !document.hidden) this.loop();
        }, { threshold: 0.05 });
        io.observe(this.canvas);
      }

      window.addEventListener('resize', () => this.resize(), { passive: true });
      document.addEventListener('visibilitychange', () => {
        if (!document.hidden && this.visible) this.loop();
      });

      this.resize();
      this.loop();
    }

    setParams(patch) {
      Object.assign(this.state, patch);
    }

    setLensTarget(nx, ny) {
      this.state.targetX = Math.max(0.22, Math.min(0.78, nx));
      this.state.targetY = Math.max(0.24, Math.min(0.76, ny));
    }

    resize() {
      if (!this.canvas) return;
      const rect = this.canvas.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2) return;
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const w = Math.floor(rect.width * dpr);
      const h = Math.floor(rect.height * dpr);
      if (this.canvas.width !== w || this.canvas.height !== h) {
        this.canvas.width = w;
        this.canvas.height = h;
      }
    }

    loop() {
      if (!this.visible || document.hidden) return;
      this.resize();
      this.state.lensX += (this.state.targetX - this.state.lensX) * 0.16;
      this.state.lensY += (this.state.targetY - this.state.lensY) * 0.16;

      if (this.gl && this.prog) {
        const gl = this.gl;
        gl.viewport(0, 0, this.canvas.width, this.canvas.height);
        gl.useProgram(this.prog);
        gl.bindVertexArray(this.vao);
        gl.uniform2f(this.u.res, this.canvas.width, this.canvas.height);
        gl.uniform1f(this.u.time, (performance.now() - this.startTime) * 0.001);
        gl.uniform2f(this.u.lensPos, this.state.lensX, this.state.lensY);
        gl.uniform2f(this.u.lensSize, 0.42, 0.48);
        gl.uniform1f(this.u.refraction, this.state.refraction);
        gl.uniform1f(this.u.dispersion, this.state.dispersion);
        gl.uniform1f(this.u.frost, this.state.frost);
        gl.uniform1f(this.u.tint, this.state.tint);
        gl.uniform1i(this.u.preset, this.state.preset);
        gl.uniform1f(this.u.lightMode, this.state.lightMode);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
      } else if (this.canvas) {
        this.renderFallback2D();
      }
      requestAnimationFrame(() => this.loop());
    }

    renderFallback2D() {
      const ctx = this.canvas.getContext('2d');
      if (!ctx) return;
      const w = this.canvas.width, h = this.canvas.height;
      const grad = ctx.createLinearGradient(0, 0, w, h);
      grad.addColorStop(0, '#1e1b4b');
      grad.addColorStop(0.5, '#0ea5e9');
      grad.addColorStop(1, '#ec4899');
      ctx.fillStyle = grad;
      ctx.fillRect(0, 0, w, h);

      const lw = w * 0.42, lh = h * 0.48;
      const lx = w * this.state.lensX - lw * 0.5;
      const ly = h * (1 - this.state.lensY) - lh * 0.5;
      ctx.save();
      ctx.fillStyle = `rgba(255,255,255,${0.08 + this.state.tint * 0.25})`;
      ctx.strokeStyle = 'rgba(255,255,255,0.65)';
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.roundRect(lx, ly, lw, lh, 24);
      ctx.fill();
      ctx.stroke();
      ctx.restore();
    }
  }

  global.ZeroOptics = { AmbientPrismField, LiquidGlassBench };
})(window);
