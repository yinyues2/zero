/**
 * Zero (零) — Interactive Product-as-Playground Engine
 * Modules:
 *  1) Live Playable Zero.exe Desktop Simulator (spring wheel-zoom, 8px magnetic edge snap,
 *     mutually-exclusive top/bottom hover bars, 4-tier button culling, alpha transparency, local file drop)
 *  2) WebGL2 Liquid Glass Optical Bench Controls & zero.toml live exporter
 *  3) Zero File-Lock Destructive Sandbox
 *  4) Tactile Mechanical Key & 5-Button Mouse Matrix (real keyboard reaction + right-click disable)
 *  5) 40+ Format Decoder Pipeline, Bilingual i18n (zh/en), Theme Switch, Tactile Audio & Ctrl+K Palette
 */

(function () {
  'use strict';

  /* ==================== Bilingual Dictionary ==================== */
  const I18N = {
    zh: {
      nav_sandbox: '桌面沙盒',
      nav_optics: '液态玻璃',
      nav_lock: '零文件占用',
      nav_input: '键鼠矩阵',
      nav_formats: '格式与架构',
      nav_download: '下载 v1.0.0',
      theme_dark: '陶瓷明光',
      theme_light: '深空钛晶',
      sfx_off: '静音',
      sfx_on: '触感音',
      eyebrow: 'Windows 11 原生开源看图器 · Rust + DirectComposition + D3D11',
      hero_title_1: '零边框，零占用，',
      hero_title_2: '原片瞬现。',
      hero_sub: '专为 Windows 11 打造的商业级开源图片查看器。7.23 MB 单文件绿色便携，双阶段原子换链无闪屏缩放，内存瞬读瞬放永不锁文件，内置可调通透液态玻璃与 40+ 格式原生解码。',
      cta_download: '免费下载 v1.0.0（Win11 x64）',
      cta_github: 'GitHub 开源仓库',
      cta_local: '拖入本地图片试玩',
      spec_start: '冷启动',
      spec_exit: '退出释放',
      spec_size: '单文件体积',
      spec_idle: '静置占用',
      hint_wheel: '滚轮缩放',
      hint_drag: '左键拖拽 · 8px 磁吸',
      hint_edge: '移至顶/底显隐控制栏',
      hint_mid: '中键立即释放',
      sample_0: '棱镜原片 .JXL',
      sample_1: '真透明 .PNG',
      sample_2: '深空 HDR .EXR',
      sample_3: '动图 .WEBP',
      drop_label: '松开鼠标 · 100% 本地内存直出（绝不上传）',
      reopen_btn: '重新启动 Zero.exe',
      release_msg: '已释放 45.2 MB 内存与显存 · 退出耗时 17 ms · 后台残留 0',
      bg_transparent: '真透明',
      bg_checker: '棋盘格',
      bg_black: '纯黑',
      bg_white: '纯白',
      sec_optics_kicker: '01 / OPTICAL ENGINE',
      sec_optics_title: '可调通透液态玻璃，实时光学实验台',
      sec_optics_desc: '直接移植自 Zero 内置 HLSL 管线的 WebGL2 光学着色器。拖动画布上的玻璃透镜并调节 4 项光学滑块：中央默认 0% 零雾化通透，边缘呈现物理弯月面折射与 RGB 棱镜色散。',
      bench_hint: '按住并拖动玻璃透镜 · 实时观察弯月面折射与 RGB 色散',
      preset_0: '紫曜丝绸',
      preset_1: '晴海流光',
      preset_2: '极夜光幕',
      preset_3: '曜金日冕',
      preset_4: '陶瓷明光',
      sl_refr: '折射 (Refraction)',
      sl_disp: '色散 (Dispersion)',
      sl_frost: '磨砂 (Frost · 默认 0%)',
      sl_tint: '浓度 (Tint)',
      btn_copy_toml: '复制 zero.toml 光学配置',
      btn_copied: '已复制到剪贴板',
      btn_reset_optics: '恢复默认',
      sec_lock_kicker: '02 / ZERO FILE-LOCK ARCHITECTURE',
      sec_lock_title: '正在看图，也能直接删图、改名、删目录',
      sec_lock_desc: 'Zero 禁用 mmap，使用 FILE_SHARE_DELETE 在毫秒内将图片、壁纸与内置鸿蒙字体完整读入内存并立即 CloseHandle。点击下方按钮亲手测试“看图时强行删除原图”。',
      trad_title: '传统查看器（mmap 句柄锁定）',
      zero_title: 'Zero（内存瞬读瞬放）',
      trad_badge: '句柄占用: 2 (LOCKED)',
      zero_badge: '活动句柄: 0 (CLEAN)',
      btn_delete_test: '立即删除正在查看的原图',
      btn_reset_lock: '重置文件实验',
      sec_input_kicker: '03 / WAITABLE VSYNC INPUT',
      sec_input_title: '全键鼠热键交互矩阵，< 0.05 ms 可抢占响应',
      sec_input_desc: '试着点击下方鼠标按键、滚轮或直接敲击你的物理键盘（Tab / R / F5 / F6 / 1 / 2 / 0 / Space / Esc）。右键点击任意键帽或鼠标按键，可体验 Zero 独有的「单项停用」机制。',
      input_hint: '提示：右键点击任意键帽或鼠标区域即可停用 / 恢复该绑定',
      sec_fmt_kicker: '04 / DECODER PIPELINE & BENCHMARKS',
      sec_fmt_title: '40+ 格式原生解码，商业级零负担性能',
      sec_fmt_desc: '点击任意分类或格式标签，实时追踪 Zero 从无锁读取到 D3D11 GPU 硬件分块呈现的完整流水线。不做图片编辑，不叠加滤镜，只做极致纯粹的看图体验。',
      pipe_1_t: '内存无锁直读',
      pipe_2_t: '专属原生解码',
      pipe_3_t: 'ICC 与 EXIF 校准',
      pipe_4_t: 'D3D11 原子呈现',
      m1_l: '冷启动首帧',
      m1_s: '无框架启动、无模糊占位过渡',
      m2_l: '中键彻底退出',
      m2_s: '0 后台常驻 · 0 托盘驻留',
      m3_l: '独立单程序',
      m3_s: '零伴随 DLL · 绿色便携免安装',
      m4_l: '静置 CPU / GPU',
      m4_s: 'Waitable DXGI VSync 零空转',
      cta_final_title: '把看图这件事，还给纯粹与速度。',
      cta_final_desc: 'MIT 协议 100% 开源，零遥测、零广告、零后台。下载解压即用，或从源码一键构建。',
      cta_copy_cmd: '复制',
      cmd_placeholder: '搜索交互实验、切换主题、复制下载命令…',
      footer_note: 'MIT 开源协议 · Windows 11 原生极速无边框图片查看器'
    },
    en: {
      nav_sandbox: 'Desktop Sandbox',
      nav_optics: 'Liquid Glass',
      nav_lock: 'Zero File-Lock',
      nav_input: 'Key & Mouse',
      nav_formats: 'Formats & Spec',
      nav_download: 'Download v1.0.0',
      theme_dark: 'Ceramic Light',
      theme_light: 'Midnight Titanium',
      sfx_off: 'Muted',
      sfx_on: 'Tactile SFX',
      eyebrow: 'Open-Source Native Windows 11 Image Viewer · Rust + DirectComposition + D3D11',
      hero_title_1: 'Zero Borders. Zero Locks.',
      hero_title_2: 'Pure Original Pixels.',
      hero_sub: 'A commercial-grade open-source image viewer engineered natively for Windows 11. 7.23 MB portable single binary, two-phase atomic flicker-free zoom, instant zero-handle memory reading, and real-time HLSL Liquid Glass optics.',
      cta_download: 'Download v1.0.0 (Win11 x64)',
      cta_github: 'View on GitHub',
      cta_local: 'Drop Your Image Here',
      spec_start: 'Cold Start',
      spec_exit: 'Exit Release',
      spec_size: 'Single Binary',
      spec_idle: 'Idle CPU/GPU',
      hint_wheel: 'Wheel Zoom',
      hint_drag: 'Drag · 8px Edge Snap',
      hint_edge: 'Top/Bottom Edge Bars',
      hint_mid: 'Middle-Click Instant Close',
      sample_0: 'Prism Macro .JXL',
      sample_1: 'True Alpha .PNG',
      sample_2: 'Deep HDR .EXR',
      sample_3: 'Animated .WEBP',
      drop_label: 'Drop to inspect in 100% local RAM (never uploaded)',
      reopen_btn: 'Relaunch Zero.exe',
      release_msg: 'Released 45.2 MB RAM & VRAM · Exited in 17 ms · 0 background tasks',
      bg_transparent: 'Transparent',
      bg_checker: 'Checker',
      bg_black: 'Black',
      bg_white: 'White',
      sec_optics_kicker: '01 / OPTICAL ENGINE',
      sec_optics_title: 'Crystal-Clear Liquid Glass Optical Bench',
      sec_optics_desc: 'Real-time WebGL2 port of Zero’s native HLSL shader pipeline. Drag the glass lens and tune all 4 optical parameters: 0% frost by default for a razor-clear center with physical meniscus refraction and RGB chromatic dispersion.',
      bench_hint: 'Drag the refractive glass lens · Observe live meniscus bending & RGB dispersion',
      preset_0: 'Amethyst Silk',
      preset_1: 'Cyan Ocean',
      preset_2: 'Polar Aurora',
      preset_3: 'Solar Corona',
      preset_4: 'Ceramic Studio',
      sl_refr: 'Refraction',
      sl_disp: 'Dispersion',
      sl_frost: 'Frost (Default 0%)',
      sl_tint: 'Tint Density',
      btn_copy_toml: 'Copy zero.toml Optics Config',
      btn_copied: 'Copied to Clipboard',
      btn_reset_optics: 'Reset Defaults',
      sec_lock_kicker: '02 / ZERO FILE-LOCK ARCHITECTURE',
      sec_lock_title: 'Delete, Rename, or Move Open Images Freely',
      sec_lock_desc: 'Zero avoids mmap and reads images, wallpapers, and embedded fonts into memory using FILE_SHARE_DELETE, closing handles immediately. Click below to delete the currently open image.',
      trad_title: 'Traditional Viewer (mmap Handle Lock)',
      zero_title: 'Zero (Read-to-RAM & Immediate CloseHandle)',
      trad_badge: 'Open Handles: 2 (LOCKED)',
      zero_badge: 'Open Handles: 0 (CLEAN)',
      btn_delete_test: 'Delete Open Source File Now',
      btn_reset_lock: 'Reset Experiment',
      sec_input_kicker: '03 / WAITABLE VSYNC INPUT',
      sec_input_title: 'Tactile Key & Mouse Matrix, < 0.05 ms Preemption',
      sec_input_desc: 'Click the mouse buttons, scroll, or press real keys on your keyboard (Tab / R / F5 / F6 / 1 / 2 / 0 / Space / Esc). Right-click any keycap or mouse zone to toggle Zero’s per-binding disable feature.',
      input_hint: 'Tip: Right-click any keycap or mouse zone to disable / re-enable that binding',
      sec_fmt_kicker: '04 / DECODER PIPELINE & BENCHMARKS',
      sec_fmt_title: '40+ Native Formats, Zero Overhead',
      sec_fmt_desc: 'Filter by category or click any format chip to trace Zero’s pipeline from zero-lock file reading to hardware D3D11 4096px GPU tiling. Pure viewing — no bloat, no filters, no background daemon.',
      pipe_1_t: 'Zero-Lock RAM Read',
      pipe_2_t: 'Native Decoder',
      pipe_3_t: 'ICC & EXIF Calibration',
      pipe_4_t: 'D3D11 Atomic Present',
      m1_l: 'Cold Start',
      m1_s: 'Instant full-res pixels, zero blurry splash',
      m2_l: 'Instant Exit',
      m2_s: '0 background services · 0 tray icons',
      m3_l: 'Single Executable',
      m3_s: '0 companion DLLs · Portable green app',
      m4_l: 'Idle CPU / GPU',
      m4_s: 'Waitable DXGI VSync sleeps at 0.00%',
      cta_final_title: 'Image Viewing, Distilled to Pure Speed.',
      cta_final_desc: '100% open-source under MIT. Zero telemetry, zero ads, zero background processes. Unzip and run.',
      cta_copy_cmd: 'Copy',
      cmd_placeholder: 'Jump to sandbox, toggle theme, copy download command…',
      footer_note: 'MIT Licensed · Native Borderless Image Viewer for Windows 11'
    }
  };

  let curLang = 'zh';
  let isLightTheme = false;
  let sfxEnabled = false;
  let audioCtx = null;

  /* ==================== Optional Tactile WebAudio Micro-SFX ==================== */
  function playTick(freq = 640, dur = 0.024, vol = 0.04) {
    if (!sfxEnabled) return;
    try {
      if (!audioCtx) {
        const AC = window.AudioContext || window.webkitAudioContext;
        if (!AC) return;
        audioCtx = new AC();
      }
      if (audioCtx.state === 'suspended') audioCtx.resume();
      const osc = audioCtx.createOscillator();
      const gain = audioCtx.createGain();
      osc.type = 'triangle';
      osc.frequency.setValueAtTime(freq, audioCtx.currentTime);
      osc.frequency.exponentialRampToValueAtTime(freq * 0.52, audioCtx.currentTime + dur);
      gain.gain.setValueAtTime(vol, audioCtx.currentTime);
      gain.gain.exponentialRampToValueAtTime(0.0001, audioCtx.currentTime + dur);
      osc.connect(gain);
      gain.connect(audioCtx.destination);
      osc.start();
      osc.stop(audioCtx.currentTime + dur);
    } catch (_) {}
  }

  /* ==================== Procedural Crisp Sample Artworks ==================== */
  function createSampleArtwork(kind) {
    const c = document.createElement('canvas');
    c.width = 960;
    c.height = 640;
    const ctx = c.getContext('2d');

    if (kind === 0) {
      // 1) Iridescent Prism Crystal Macro (.JXL)
      const bg = ctx.createLinearGradient(0, 0, 960, 640);
      bg.addColorStop(0, '#070b1a');
      bg.addColorStop(0.5, '#131d3d');
      bg.addColorStop(1, '#26143b');
      ctx.fillStyle = bg;
      ctx.fillRect(0, 0, 960, 640);

      // Luminous spectral beams
      const beams = [
        [240, 210, 320, 'rgba(56,189,248,0.52)'],
        [710, 420, 340, 'rgba(244,114,182,0.48)'],
        [480, 310, 280, 'rgba(129,140,248,0.56)']
      ];
      for (const [x, y, r, col] of beams) {
        const g = ctx.createRadialGradient(x, y, 10, x, y, r);
        g.addColorStop(0, col);
        g.addColorStop(1, 'rgba(0,0,0,0)');
        ctx.fillStyle = g;
        ctx.fillRect(0, 0, 960, 640);
      }

      // Precision concentric optical aperture rings
      ctx.save();
      ctx.translate(480, 320);
      for (let i = 0; i < 6; i++) {
        ctx.beginPath();
        ctx.arc(0, 0, 72 + i * 38, 0, Math.PI * 2);
        ctx.strokeStyle = i % 2 === 0 ? 'rgba(165,243,252,0.38)' : 'rgba(199,210,254,0.22)';
        ctx.lineWidth = i === 2 ? 2.5 : 1.2;
        ctx.stroke();
      }
      // Sculpted prism crystal hexagon
      ctx.beginPath();
      for (let i = 0; i < 6; i++) {
        const a = (i * Math.PI) / 3 - Math.PI / 6;
        const px = Math.cos(a) * 164;
        const py = Math.sin(a) * 164;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.closePath();
      const facet = ctx.createLinearGradient(-150, -150, 160, 160);
      facet.addColorStop(0, 'rgba(103,232,249,0.52)');
      facet.addColorStop(0.5, 'rgba(129,140,248,0.28)');
      facet.addColorStop(1, 'rgba(244,114,182,0.50)');
      ctx.fillStyle = facet;
      ctx.fill();
      ctx.lineWidth = 2.5;
      ctx.strokeStyle = 'rgba(255,255,255,0.82)';
      ctx.stroke();

      // Inner refractive crystal triangle & light rays
      ctx.beginPath();
      ctx.moveTo(0, -118);
      ctx.lineTo(106, 76);
      ctx.lineTo(-106, 76);
      ctx.closePath();
      const triG = ctx.createLinearGradient(0, -118, 0, 76);
      triG.addColorStop(0, 'rgba(255,255,255,0.88)');
      triG.addColorStop(1, 'rgba(56,189,248,0.16)');
      ctx.fillStyle = triG;
      ctx.fill();
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 2;
      ctx.stroke();

      // Micro calibration ticks (showcases sharp 1:1 / Mitchell-Netravali zoom)
      for (let k = 0; k < 48; k++) {
        const ang = (k / 48) * Math.PI * 2;
        const r1 = 228;
        const r2 = k % 4 === 0 ? 244 : 236;
        ctx.beginPath();
        ctx.moveTo(Math.cos(ang) * r1, Math.sin(ang) * r1);
        ctx.lineTo(Math.cos(ang) * r2, Math.sin(ang) * r2);
        ctx.strokeStyle = k % 4 === 0 ? 'rgba(255,255,255,0.75)' : 'rgba(255,255,255,0.28)';
        ctx.lineWidth = k % 4 === 0 ? 2 : 1;
        ctx.stroke();
      }
      ctx.restore();

      ctx.fillStyle = 'rgba(255,255,255,0.78)';
      ctx.font = '600 18px "JetBrains Mono", monospace';
      ctx.fillText('ZERO OPTICAL SPECIMEN // DISPLAY-P3 · MITCHELL-NETRAVALI 4x4', 42, 594);
    } else if (kind === 1) {
      // 2) True Alpha Transparent PNG Specimen (REAL alpha = 0 outer pixels!)
      ctx.clearRect(0, 0, 960, 640);
      ctx.save();
      ctx.translate(480, 320);

      // Floating holographic optical ring with transparent center hole & transparent exterior
      const outer = ctx.createLinearGradient(-220, -220, 220, 220);
      outer.addColorStop(0, '#67e8f9');
      outer.addColorStop(0.5, '#818cf8');
      outer.addColorStop(1, '#f472b6');

      ctx.beginPath();
      ctx.arc(0, 0, 212, 0, Math.PI * 2);
      ctx.arc(0, 0, 126, 0, Math.PI * 2, true);
      ctx.fillStyle = outer;
      ctx.fill();

      // Inner titanium bevel ring
      ctx.beginPath();
      ctx.arc(0, 0, 196, 0, Math.PI * 2);
      ctx.strokeStyle = 'rgba(255,255,255,0.88)';
      ctx.lineWidth = 3;
      ctx.stroke();

      ctx.beginPath();
      ctx.arc(0, 0, 138, 0, Math.PI * 2);
      ctx.strokeStyle = 'rgba(15,23,42,0.55)';
      ctx.lineWidth = 6;
      ctx.stroke();

      // 8 precision aperture blades around the transparent center
      for (let i = 0; i < 8; i++) {
        ctx.save();
        ctx.rotate((i * Math.PI) / 4);
        ctx.beginPath();
        ctx.roundRect(148, -14, 48, 28, 8);
        ctx.fillStyle = 'rgba(9, 13, 28, 0.84)';
        ctx.fill();
        ctx.strokeStyle = 'rgba(255,255,255,0.65)';
        ctx.lineWidth = 1.5;
        ctx.stroke();
        ctx.restore();
      }

      // Floating crisp label pill
      ctx.fillStyle = 'rgba(10, 14, 28, 0.86)';
      ctx.beginPath();
      ctx.roundRect(-146, 228, 292, 40, 20);
      ctx.fill();
      ctx.strokeStyle = 'rgba(103, 232, 249, 0.72)';
      ctx.lineWidth = 1.5;
      ctx.stroke();
      ctx.fillStyle = '#f8fafc';
      ctx.font = '600 15px "JetBrains Mono", monospace';
      ctx.textAlign = 'center';
      ctx.fillText('TRUE ALPHA=0 · SEE DESKTOP', 0, 253);
      ctx.restore();
    } else if (kind === 2) {
      // 3) Deep-Field Nebula HDR (.EXR)
      const bg = ctx.createRadialGradient(460, 290, 20, 480, 320, 560);
      bg.addColorStop(0, '#1e1b4b');
      bg.addColorStop(0.42, '#0c1532');
      bg.addColorStop(1, '#04060f');
      ctx.fillStyle = bg;
      ctx.fillRect(0, 0, 960, 640);

      const clouds = [
        [320, 270, 270, 'rgba(249,115,22,0.44)'],
        [590, 340, 290, 'rgba(56,189,248,0.42)'],
        [450, 210, 210, 'rgba(244,63,94,0.34)'],
        [490, 360, 190, 'rgba(250,204,21,0.34)']
      ];
      for (const [x, y, r, col] of clouds) {
        const g = ctx.createRadialGradient(x, y, 8, x, y, r);
        g.addColorStop(0, col);
        g.addColorStop(1, 'rgba(0,0,0,0)');
        ctx.fillStyle = g;
        ctx.fillRect(0, 0, 960, 640);
      }

      // Deterministic starfield
      let seed = 4219;
      const rand = () => {
        seed = (seed * 16807) % 2147483647;
        return (seed - 1) / 2147483646;
      };
      for (let i = 0; i < 240; i++) {
        const x = rand() * 960;
        const y = rand() * 640;
        const r = rand() > 0.92 ? 2.6 : (rand() * 1.4 + 0.4);
        ctx.fillStyle = rand() > 0.7 ? `rgba(186,230,253,${0.4 + rand() * 0.6})` : `rgba(255,247,237,${0.35 + rand() * 0.65})`;
        ctx.beginPath();
        ctx.arc(x, y, r, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.fillStyle = 'rgba(255,255,255,0.72)';
      ctx.font = '600 17px "JetBrains Mono", monospace';
      ctx.fillText('OPENEXR 32-BIT LINEAR · TONE-MAPPED GPU VIEWPORT', 40, 594);
    }

    return c;
  }

  function drawAnimatedWaveform(canvas, frameIdx) {
    const ctx = canvas.getContext('2d');
    const w = canvas.width, h = canvas.height;
    const t = frameIdx * 0.11;
    const bg = ctx.createLinearGradient(0, 0, w, h);
    bg.addColorStop(0, '#090e20');
    bg.addColorStop(0.5, '#131838');
    bg.addColorStop(1, '#1e1134');
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);

    const colors = ['#38bdf8', '#818cf8', '#f472b6', '#34d399'];
    for (let layer = 0; layer < 4; layer++) {
      ctx.beginPath();
      for (let x = 0; x <= w; x += 8) {
        const nx = x / w;
        const env = Math.sin(nx * Math.PI);
        const y = h * 0.5
          + Math.sin(nx * 10 + t * (1 + layer * 0.25) + layer * 1.2) * (95 * env)
          + Math.cos(nx * 18 - t * 1.3 + layer) * (36 * env);
        if (x === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = colors[layer];
      ctx.lineWidth = 4 - layer * 0.5;
      ctx.shadowColor = colors[layer];
      ctx.shadowBlur = 18;
      ctx.stroke();
    }
    ctx.shadowBlur = 0;
    ctx.fillStyle = 'rgba(255,255,255,0.82)';
    ctx.font = '600 18px "JetBrains Mono", monospace';
    ctx.fillText(`ANIMATED WEBP · FRAME ${String((frameIdx % 120) + 1).padStart(3, '0')} / 120 · 60 FPS`, 40, 594);
  }

  const SAMPLES = [
    {
      name: 'prism_crystal.jxl',
      fmt: 'JXL',
      dims: '3840 × 2160 (8.29 MP)',
      size: '1.84 MB',
      color: 'Display-P3 · 10-bit',
      decode: '3.2 ms',
      exif: 'Zero Optical Lab · f/1.4 · ISO 100',
      animated: false,
      alpha: false
    },
    {
      name: 'alpha_aperture.png',
      fmt: 'PNG',
      dims: '2048 × 1536 (3.15 MP)',
      size: '612 KB',
      color: 'sRGB · RGBA Premul',
      decode: '1.4 ms',
      exif: 'True Per-Pixel Transparent Canvas',
      animated: false,
      alpha: true
    },
    {
      name: 'carina_nebula.exr',
      fmt: 'EXR',
      dims: '4096 × 2560 (10.49 MP)',
      size: '14.6 MB',
      color: 'Linear Float32 · HDR',
      decode: '6.8 ms',
      exif: 'OpenEXR · 4096px GPU Auto-Tile',
      animated: false,
      alpha: false
    },
    {
      name: 'kinetic_wave.webp',
      fmt: 'WEBP',
      dims: '1920 × 1280 (120 Frames)',
      size: '940 KB',
      color: 'sRGB · Animated 60fps',
      decode: '2.1 ms',
      exif: 'Space 暂停 · , / . 逐帧步进',
      animated: true,
      alpha: false
    }
  ];

  /* ==================== Module 1: Hero Playable Zero.exe Stage ==================== */
  function initHeroSandbox() {
    const viewport = document.getElementById('desktopViewport');
    const winEl = document.getElementById('zeroWin');
    const canvas = document.getElementById('zeroCanvas');
    const topBar = document.getElementById('zeroOscTop');
    const botBar = document.getElementById('zeroOscBot');
    const toastEl = document.getElementById('zeroZoomToast');
    const hudEl = document.getElementById('zeroHud');
    const plEl = document.getElementById('zeroPlaylist');
    const closedEl = document.getElementById('zeroClosedOverlay');
    const backdropBar = document.getElementById('backdropBar');
    const titleEl = document.getElementById('oscFileTitle');
    const zoomReadout = document.getElementById('telZoom');
    const rectReadout = document.getElementById('telRect');
    const snapReadout = document.getElementById('telSnap');
    const snapL = document.getElementById('snapL');
    const snapR = document.getElementById('snapR');
    const snapT = document.getElementById('snapT');
    const snapB = document.getElementById('snapB');

    if (!viewport || !winEl || !canvas) return;

    const artCache = [createSampleArtwork(0), createSampleArtwork(1), createSampleArtwork(2), null];
    let customBitmap = null;
    let customMeta = null;

    const st = {
      idx: 0,
      zoom: 1.0,
      targetZoom: 1.0,
      cx: 0,
      cy: 0,
      baseW: 480,
      baseH: 320,
      rot: 0,
      flipH: false,
      hud: false,
      playlist: false,
      fullscreen: false,
      closed: false,
      playing: true,
      frame: 0,
      backdrop: 'transparent',
      dragging: false,
      dragOffX: 0,
      dragOffY: 0,
      velX: 0,
      lastDragX: 0,
      toastTimer: null
    };

    function getStageWork() {
      const r = viewport.getBoundingClientRect();
      return { w: r.width, h: Math.max(240, r.height - 38) };
    }

    function centerWindow() {
      const work = getStageWork();
      st.baseW = Math.min(540, Math.round(work.w * 0.56));
      st.baseH = Math.round(st.baseW * (2 / 3));
      if (st.baseH > work.h * 0.78) {
        st.baseH = Math.round(work.h * 0.78);
        st.baseW = Math.round(st.baseH * 1.5);
      }
      st.cx = work.w * 0.5;
      st.cy = work.h * 0.5;
    }

    function renderCurrentArt() {
      const ctx = canvas.getContext('2d');
      canvas.width = 960;
      canvas.height = 640;
      ctx.clearRect(0, 0, 960, 640);
      ctx.save();
      ctx.translate(480, 320);
      ctx.rotate((st.rot * Math.PI) / 2);
      ctx.scale(st.flipH ? -1 : 1, 1);

      if (customBitmap && st.idx === -1) {
        const iw = customBitmap.width, ih = customBitmap.height;
        const sc = Math.min(960 / iw, 640 / ih);
        ctx.drawImage(customBitmap, (-iw * sc) / 2, (-ih * sc) / 2, iw * sc, ih * sc);
      } else if (st.idx === 3) {
        ctx.restore();
        drawAnimatedWaveform(canvas, st.frame);
        return;
      } else {
        const src = artCache[st.idx] || artCache[0];
        ctx.drawImage(src, -480, -320, 960, 640);
      }
      ctx.restore();
    }

    function updateMetaUI() {
      const meta = (st.idx === -1 && customMeta) ? customMeta : SAMPLES[Math.max(0, st.idx)];
      if (titleEl) titleEl.textContent = `${meta.name} [${st.idx === -1 ? 'Local' : `${st.idx + 1}/4`}]`;
      const hudBody = document.getElementById('hudBody');
      if (hudBody) {
        hudBody.innerHTML = `
          <div class="hud-hdr"><span>${meta.name}</span><span class="hud-badge">${meta.fmt}</span></div>
          <div class="hud-row"><span>尺寸</span><span>${meta.dims}</span></div>
          <div class="hud-row"><span>缩放</span><span>${Math.round(st.targetZoom * 100)}%</span></div>
          <div class="hud-row"><span>体积</span><span>${meta.size}</span></div>
          <div class="hud-row"><span>色彩</span><span>${meta.color}</span></div>
          <div class="hud-row"><span>解码</span><span>${meta.decode}</span></div>
          <div class="hud-row"><span>备注</span><span>${meta.exif}</span></div>
        `;
      }
      if (backdropBar) {
        backdropBar.style.display = (meta.alpha || st.idx === -1) ? 'flex' : 'none';
      }
      document.querySelectorAll('.sample-btn').forEach((b) => {
        b.classList.toggle('active', Number(b.dataset.sample) === st.idx);
      });
      document.querySelectorAll('.pl-item').forEach((b) => {
        b.classList.toggle('active', Number(b.dataset.sample) === st.idx);
      });
      const playBtn = document.getElementById('btnOscPlay');
      if (playBtn) {
        playBtn.style.display = meta.animated ? 'inline-flex' : 'none';
        playBtn.textContent = st.playing ? '⏸' : '▶';
      }
    }

    function showToast(pct) {
      if (!toastEl) return;
      toastEl.textContent = `${Math.round(pct)}%`;
      toastEl.classList.add('show');
      clearTimeout(st.toastTimer);
      st.toastTimer = setTimeout(() => toastEl.classList.remove('show'), 720);
    }

    function applyBackdrop(mode) {
      st.backdrop = mode;
      winEl.classList.remove('bg-transparent', 'bg-checker', 'bg-black', 'bg-white');
      winEl.classList.add(`bg-${mode}`);
      document.querySelectorAll('.backdrop-pill').forEach((p) => {
        p.classList.toggle('active', p.dataset.bg === mode);
      });
    }

    function selectSample(idx) {
      st.idx = idx;
      st.rot = 0;
      st.flipH = false;
      st.closed = false;
      winEl.classList.remove('closed');
      closedEl.classList.remove('show');
      if (idx === 1) applyBackdrop('transparent');
      else applyBackdrop('black');
      renderCurrentArt();
      updateMetaUI();
      playTick(680, 0.022);
    }

    function flashSnap(el, show) {
      if (el) el.classList.toggle('show', !!show);
    }

    function clearSnapGuides() {
      flashSnap(snapL, false);
      flashSnap(snapR, false);
      flashSnap(snapT, false);
      flashSnap(snapB, false);
    }

    function closeZero() {
      st.closed = true;
      winEl.classList.add('closed');
      closedEl.classList.add('show');
      topBar.classList.remove('visible');
      botBar.classList.remove('visible');
      playTick(320, 0.04, 0.05);
    }

    function reopenZero() {
      st.closed = false;
      st.fullscreen = false;
      st.targetZoom = 1.0;
      st.zoom = 1.0;
      centerWindow();
      winEl.classList.remove('closed');
      closedEl.classList.remove('show');
      playTick(760, 0.028);
    }

    // Spring animation loop (60/120fps)
    function tick() {
      const work = getStageWork();
      st.zoom += (st.targetZoom - st.zoom) * 0.22;
      if (Math.abs(st.targetZoom - st.zoom) < 0.001) st.zoom = st.targetZoom;

      let w, h, left, top;
      if (st.fullscreen) {
        w = work.w;
        h = work.h;
        left = 0;
        top = 0;
      } else {
        w = Math.max(136, Math.round(st.baseW * st.zoom));
        h = Math.max(92, Math.round(st.baseH * st.zoom));
        left = Math.round(st.cx - w * 0.5);
        top = Math.round(st.cy - h * 0.5);
      }

      st.velX *= 0.84;
      const tilt = st.dragging ? Math.max(-2.2, Math.min(2.2, st.velX * 0.09)) : 0;

      winEl.style.width = `${w}px`;
      winEl.style.height = `${h}px`;
      winEl.style.transform = `translate3d(${left}px, ${top}px, 0) rotate(${tilt.toFixed(2)}deg)`;

      // Authentic 4-tier small-window button culling
      winEl.classList.toggle('tier-tiny', w < 220);
      winEl.classList.toggle('tier-small', w >= 220 && w < 360);

      if (zoomReadout) zoomReadout.textContent = `${Math.round(st.zoom * 100)}%`;
      if (rectReadout) rectReadout.textContent = `${w}×${h}`;

      if (st.idx === 3 && st.playing && !st.closed && !document.hidden) {
        st.frame = (st.frame + 1) % 120;
        drawAnimatedWaveform(canvas, st.frame);
      }

      requestAnimationFrame(tick);
    }

    // Wheel Zoom (whole-window, center-anchored, zero picture frame!)
    winEl.addEventListener('wheel', (e) => {
      e.preventDefault();
      if (st.closed) return;
      if (st.fullscreen) st.fullscreen = false;
      const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
      st.targetZoom = Math.max(0.32, Math.min(2.35, st.targetZoom * factor));
      showToast(st.targetZoom * 100);
      updateMetaUI();
      playTick(e.deltaY < 0 ? 740 : 520, 0.016, 0.025);
    }, { passive: false });

    // Mutually-exclusive top/bottom edge sensor bars
    winEl.addEventListener('pointermove', (e) => {
      if (st.dragging || st.closed) return;
      const r = winEl.getBoundingClientRect();
      const ry = (e.clientY - r.top) / Math.max(r.height, 1);
      const inTop = ry <= 0.24;
      const inBot = !inTop && ry >= 0.72;
      topBar.classList.toggle('visible', inTop);
      botBar.classList.toggle('visible', inBot);
    });

    winEl.addEventListener('pointerleave', () => {
      topBar.classList.remove('visible');
      botBar.classList.remove('visible');
    });

    // Instant Drag + 8px Magnetic Edge Snapping (Shift bypasses!)
    winEl.addEventListener('pointerdown', (e) => {
      if (e.target.closest('button') || e.target.closest('.zero-playlist') || e.target.closest('.zero-hud')) return;
      if (e.button === 1) {
        e.preventDefault();
        closeZero();
        return;
      }
      if (e.button !== 0 || st.fullscreen) return;
      st.dragging = true;
      const vr = viewport.getBoundingClientRect();
      st.dragOffX = (e.clientX - vr.left) - st.cx;
      st.dragOffY = (e.clientY - vr.top) - st.cy;
      st.lastDragX = e.clientX;
      winEl.setPointerCapture(e.pointerId);
    });

    winEl.addEventListener('pointermove', (e) => {
      if (!st.dragging) return;
      const work = getStageWork();
      const vr = viewport.getBoundingClientRect();
      const w = Math.max(136, Math.round(st.baseW * st.zoom));
      const h = Math.max(92, Math.round(st.baseH * st.zoom));
      let ncx = (e.clientX - vr.left) - st.dragOffX;
      let ncy = (e.clientY - vr.top) - st.dragOffY;
      st.velX = e.clientX - st.lastDragX;
      st.lastDragX = e.clientX;

      const snapPx = e.shiftKey ? 0 : 12;
      let snapped = [];
      let l = ncx - w * 0.5, r = ncx + w * 0.5, t = ncy - h * 0.5, b = ncy + h * 0.5;
      clearSnapGuides();

      if (snapPx > 0) {
        if (Math.abs(l) <= snapPx) { ncx = w * 0.5; flashSnap(snapL, true); snapped.push('L'); }
        else if (Math.abs(r - work.w) <= snapPx) { ncx = work.w - w * 0.5; flashSnap(snapR, true); snapped.push('R'); }

        if (Math.abs(t) <= snapPx) { ncy = h * 0.5; flashSnap(snapT, true); snapped.push('T'); }
        else if (Math.abs(b - work.h) <= snapPx) { ncy = work.h - h * 0.5; flashSnap(snapB, true); snapped.push('B'); }
      }

      st.cx = Math.max(-w * 0.35, Math.min(work.w + w * 0.35, ncx));
      st.cy = Math.max(-h * 0.35, Math.min(work.h + h * 0.35, ncy));
      if (snapReadout) {
        snapReadout.textContent = e.shiftKey ? 'SHIFT-FREE' : (snapped.length ? `SNAP:${snapped.join('+')}` : 'DWM-DRAG');
      }
    });

    const endDrag = () => {
      if (!st.dragging) return;
      st.dragging = false;
      setTimeout(clearSnapGuides, 260);
    };
    winEl.addEventListener('pointerup', endDrag);
    winEl.addEventListener('pointercancel', endDrag);

    // Double-click Fullscreen toggle
    winEl.addEventListener('dblclick', (e) => {
      if (e.target.closest('button')) return;
      st.fullscreen = !st.fullscreen;
      playTick(820, 0.028);
    });

    // Click blank area dismisses HUD / File List
    winEl.addEventListener('click', (e) => {
      if (e.target.closest('button') || e.target.closest('.zero-playlist') || e.target.closest('.zero-hud')) return;
      if (st.hud || st.playlist) {
        st.hud = false;
        st.playlist = false;
        hudEl.classList.remove('show');
        plEl.classList.remove('show');
      }
    });

    // OSC & Stage Buttons
    document.getElementById('btnOscClose')?.addEventListener('click', closeZero);
    document.getElementById('btnReopenZero')?.addEventListener('click', reopenZero);
    document.getElementById('btnOscFull')?.addEventListener('click', () => { st.fullscreen = !st.fullscreen; playTick(800); });
    document.getElementById('btnOscFit')?.addEventListener('click', () => {
      st.fullscreen = false;
      st.targetZoom = 1.0;
      centerWindow();
      showToast(100);
      playTick(620);
    });
    document.getElementById('btnOscRot')?.addEventListener('click', () => {
      st.rot = (st.rot + 1) % 4;
      renderCurrentArt();
      playTick(700);
    });
    document.getElementById('btnOscHud')?.addEventListener('click', () => {
      st.hud = !st.hud;
      hudEl.classList.toggle('show', st.hud);
      playTick(660);
    });
    document.getElementById('btnOscPl')?.addEventListener('click', () => {
      st.playlist = !st.playlist;
      plEl.classList.toggle('show', st.playlist);
      playTick(660);
    });
    document.getElementById('btnOscPrev')?.addEventListener('click', () => {
      selectSample((Math.max(0, st.idx) + SAMPLES.length - 1) % SAMPLES.length);
    });
    document.getElementById('btnOscNext')?.addEventListener('click', () => {
      selectSample((Math.max(0, st.idx) + 1) % SAMPLES.length);
    });
    document.getElementById('btnOscPlay')?.addEventListener('click', () => {
      st.playing = !st.playing;
      updateMetaUI();
      playTick(600);
    });

    document.querySelectorAll('.sample-btn, .pl-item').forEach((btn) => {
      btn.addEventListener('click', () => selectSample(Number(btn.dataset.sample)));
    });
    document.querySelectorAll('.backdrop-pill').forEach((pill) => {
      pill.addEventListener('click', () => { applyBackdrop(pill.dataset.bg); playTick(640); });
    });

    // Local Drag & Drop + File Picker (100% client-side, zero network upload)
    function loadLocalFile(file) {
      if (!file || !file.type.startsWith('image/')) return;
      const reader = new FileReader();
      reader.onload = () => {
        const img = new Image();
        img.onload = () => {
          customBitmap = img;
          const kb = (file.size / 1024).toFixed(1);
          customMeta = {
            name: file.name,
            fmt: (file.name.split('.').pop() || 'IMG').toUpperCase(),
            dims: `${img.width} × ${img.height}`,
            size: file.size > 1048576 ? `${(file.size / 1048576).toFixed(2)} MB` : `${kb} KB`,
            color: 'Local RAM · 0 Upload',
            decode: '< 2.0 ms',
            exif: '本地文件零锁直出',
            animated: false,
            alpha: true
          };
          st.idx = -1;
          st.rot = 0;
          st.closed = false;
          winEl.classList.remove('closed');
          closedEl.classList.remove('show');
          applyBackdrop('transparent');
          renderCurrentArt();
          updateMetaUI();
          playTick(840, 0.03);
        };
        img.src = reader.result;
      };
      reader.readAsDataURL(file);
    }

    viewport.addEventListener('dragover', (e) => { e.preventDefault(); viewport.classList.add('drag-over'); });
    viewport.addEventListener('dragleave', () => viewport.classList.remove('drag-over'));
    viewport.addEventListener('drop', (e) => {
      e.preventDefault();
      viewport.classList.remove('drag-over');
      const file = e.dataTransfer?.files?.[0];
      if (file) loadLocalFile(file);
    });

    const localInput = document.getElementById('localFileInput');
    document.getElementById('btnLoadLocal')?.addEventListener('click', () => localInput?.click());
    localInput?.addEventListener('change', (e) => {
      const f = e.target.files?.[0];
      if (f) loadLocalFile(f);
      e.target.value = '';
    });

    window.addEventListener('resize', centerWindow, { passive: true });
    centerWindow();
    selectSample(0);
    tick();

    return {
      triggerAction(code) {
        if (st.closed && code !== 'Esc') reopenZero();
        if (code === 'R') { st.rot = (st.rot + 1) % 4; renderCurrentArt(); }
        else if (code === 'H') { st.flipH = !st.flipH; renderCurrentArt(); }
        else if (code === 'Tab') { st.hud = !st.hud; hudEl.classList.toggle('show', st.hud); }
        else if (code === 'F6') { st.playlist = !st.playlist; plEl.classList.toggle('show', st.playlist); }
        else if (code === '1') { st.targetZoom = 0.5; showToast(50); }
        else if (code === '2') { st.targetZoom = 1.0; showToast(100); }
        else if (code === '0') { st.fullscreen = false; st.targetZoom = 1.0; centerWindow(); showToast(100); }
        else if (code === 'Space') { selectSample(3); st.playing = !st.playing; updateMetaUI(); }
        else if (code === 'WheelUp') { st.targetZoom = Math.min(2.35, st.targetZoom * 1.15); showToast(st.targetZoom * 100); }
        else if (code === 'WheelDown') { st.targetZoom = Math.max(0.35, st.targetZoom / 1.15); showToast(st.targetZoom * 100); }
        else if (code === 'SideUp') { selectSample((Math.max(0, st.idx) + 1) % SAMPLES.length); }
        else if (code === 'SideDown') { selectSample((Math.max(0, st.idx) + SAMPLES.length - 1) % SAMPLES.length); }
        else if (code === 'MidClick' || code === 'Esc') { closeZero(); }
      }
    };
  }

  /* ==================== Module 2: WebGL2 Liquid Glass Optical Bench ==================== */
  function initOpticalBench() {
    const canvas = document.getElementById('glassBenchCanvas');
    const wrap = document.getElementById('benchWrap');
    if (!canvas || !window.ZeroOptics) return null;

    const bench = new window.ZeroOptics.LiquidGlassBench(canvas);
    const slRefr = document.getElementById('slRefr');
    const slDisp = document.getElementById('slDisp');
    const slFrost = document.getElementById('slFrost');
    const slTint = document.getElementById('slTint');
    const valRefr = document.getElementById('valRefr');
    const valDisp = document.getElementById('valDisp');
    const valFrost = document.getElementById('valFrost');
    const valTint = document.getElementById('valTint');
    const tomlPre = document.getElementById('tomlPreview');
    const readout = document.getElementById('benchReadout');

    const presetNames = ['warp_default', 'ocean_flow', 'polar_aurora', 'solar_corona', 'ceramic_studio'];
    let curPreset = 0;

    function syncBench() {
      const r = Number(slRefr.value);
      const d = Number(slDisp.value);
      const f = Number(slFrost.value);
      const t = Number(slTint.value);
      valRefr.textContent = `${r}%`;
      valDisp.textContent = `${d}%`;
      valFrost.textContent = `${f}%`;
      valTint.textContent = `${t}%`;

      bench.setParams({
        refraction: r / 100,
        dispersion: d / 100,
        frost: f / 100,
        tint: t / 100,
        preset: curPreset
      });

      tomlPre.textContent = [
        '[general]',
        'ui_theme = "liquid_glass"',
        `dynamic_wallpaper = "${presetNames[curPreset]}"`,
        `glass_refraction = ${r}`,
        `glass_dispersion = ${d}`,
        `glass_frost = ${f}`,
        `glass_tint = ${t}`
      ].join('\n');

      if (readout) {
        readout.textContent = `REFR ${r}% · DISP ${d}% · FROST ${f}% · TINT ${t}%`;
      }
    }

    [slRefr, slDisp, slFrost, slTint].forEach((el) => {
      el?.addEventListener('input', () => { syncBench(); playTick(500 + Number(el.value) * 3, 0.012, 0.018); });
    });

    document.querySelectorAll('.preset-pill').forEach((btn) => {
      btn.addEventListener('click', () => {
        curPreset = Number(btn.dataset.preset);
        document.querySelectorAll('.preset-pill').forEach((b) => b.classList.toggle('active', b === btn));
        syncBench();
        playTick(720, 0.02);
      });
    });

    document.getElementById('btnResetOptics')?.addEventListener('click', () => {
      slRefr.value = 68;
      slDisp.value = 65;
      slFrost.value = 0;
      slTint.value = 12;
      syncBench();
      playTick(640);
    });

    document.getElementById('btnCopyToml')?.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(tomlPre.textContent);
        const btn = document.getElementById('btnCopyToml');
        const old = btn.textContent;
        btn.textContent = I18N[curLang].btn_copied;
        playTick(880, 0.028);
        setTimeout(() => { btn.textContent = old; }, 1600);
      } catch (_) {}
    });

    // Pointer-draggable lens on WebGL2 optical bench
    let draggingLens = false;
    function updateLensFromEvent(e) {
      const r = wrap.getBoundingClientRect();
      const nx = (e.clientX - r.left) / Math.max(r.width, 1);
      const ny = 1.0 - (e.clientY - r.top) / Math.max(r.height, 1);
      bench.setLensTarget(nx, ny);
    }

    wrap.addEventListener('pointerdown', (e) => {
      draggingLens = true;
      wrap.setPointerCapture(e.pointerId);
      updateLensFromEvent(e);
      playTick(760, 0.018);
    });
    wrap.addEventListener('pointermove', (e) => {
      if (draggingLens) updateLensFromEvent(e);
    });
    wrap.addEventListener('pointerup', () => { draggingLens = false; });
    wrap.addEventListener('pointercancel', () => { draggingLens = false; });

    syncBench();
    return bench;
  }

  /* ==================== Module 3: Zero File-Lock Destructive Sandbox ==================== */
  function initFileLockLab() {
    const btnDel = document.getElementById('btnDeleteLockTest');
    const btnReset = document.getElementById('btnResetLockTest');
    const tradCard = document.getElementById('tradCard');
    const tradToast = document.getElementById('tradToast');
    const zeroToast = document.getElementById('zeroToast');
    const zeroFile = document.getElementById('zeroFileItem');
    const zeroStatus = document.getElementById('zeroFileState');

    function resetLab() {
      tradToast.className = 'win-error-toast';
      tradToast.textContent = curLang === 'zh'
        ? '等待触发删除测试… 文件句柄持续被进程持有中'
        : 'Waiting for delete test… file handle remains held by process';
      zeroToast.className = 'win-error-toast';
      zeroToast.textContent = curLang === 'zh'
        ? '句柄已在 0.4ms 读取后关闭 · 随时可安全删除或重命名'
        : 'Handle closed after 0.4ms RAM read · safe to delete or rename anytime';
      zeroFile.classList.remove('deleted');
      if (zeroStatus) zeroStatus.textContent = 'hero_raw_4k.png · 18.4 MB';
    }

    btnDel?.addEventListener('click', () => {
      tradCard.classList.remove('shake');
      void tradCard.offsetWidth;
      tradCard.classList.add('shake');

      tradToast.className = 'win-error-toast error';
      tradToast.textContent = curLang === 'zh'
        ? '✕ 操作无法完成：文件已在另一个程序中打开 (0x80070020 SHARING_VIOLATION)'
        : '✕ Action cannot be completed: file is open in another program (0x80070020)';

      zeroFile.classList.add('deleted');
      zeroToast.className = 'win-error-toast success';
      zeroToast.textContent = curLang === 'zh'
        ? '✓ STATUS_SUCCESS：原图已立即删除移入回收站，Zero 显存画面继续流畅查看！'
        : '✓ STATUS_SUCCESS: Source deleted immediately while Zero keeps rendering seamlessly from VRAM!';
      if (zeroStatus) zeroStatus.textContent = curLang === 'zh' ? '已从磁盘安全移除 · 画面仍驻留显存' : 'Removed from disk · Live in GPU VRAM';
      playTick(880, 0.03, 0.045);
    });

    btnReset?.addEventListener('click', () => {
      resetLab();
      playTick(540, 0.02);
    });

    resetLab();
  }

  /* ==================== Module 4: Tactile Key & Mouse Matrix ==================== */
  function initInputMatrix(heroApi) {
    const monitorKey = document.getElementById('monKey');
    const monitorDesc = document.getElementById('monDesc');
    const monitorLat = document.getElementById('monLat');
    const disabledSet = new Set();

    const ACTIONS = {
      WheelUp: ['滚轮上 / Wheel Up', '透明信封无闪屏放大 (+10%)'],
      WheelDown: ['滚轮下 / Wheel Down', '透明信封无闪屏缩小 (-10%)'],
      MidClick: ['中键单击 / Middle Click', '立即关闭并释放全部内存与显存 (~17 ms)'],
      SideUp: ['上侧键 / XButton2', '切换下一张图片（可与下侧键互换）'],
      SideDown: ['下侧键 / XButton1', '切换上一张图片'],
      LeftDrag: ['左键按住 / Left Drag', 'SC_DRAGMOVE 零顿挫拖动 + 8px 边缘磁吸'],
      RightClick: ['右键单击 / Right Click', '分层精简右键菜单（支持改绑或停用）'],
      F5: ['F5', '打开统一单窗内嵌设置（常规/浏览/键鼠/关联/关于）'],
      F6: ['F6', '展开 / 收起带滚动条的现代文件列表抽屉'],
      Tab: ['Tab', '切换左上角分组 EXIF / 色彩 / 尺寸浮层'],
      '1': ['1', '快速缩放至 50% 视图'],
      '2': ['2', '原分辨率 100% 像素级 1:1 直出'],
      '0': ['0', '智能适应屏幕工作区（无黑边）'],
      R: ['R', '顺时针 90° 无损视图旋转（不改写原文件）'],
      H: ['H', '水平镜像翻转（纯视图只读）'],
      Space: ['Space', '动图（GIF / APNG / WebP）播放与暂停'],
      Esc: ['Esc', '优先收起浮层/设置；无浮层时瞬时退出']
    };

    function fireBinding(code, el) {
      if (disabledSet.has(code)) {
        if (monitorKey) monitorKey.textContent = `${code} (已停用)`;
        if (monitorDesc) monitorDesc.textContent = curLang === 'zh' ? '该绑定已右键停用 · 再次右键可恢复' : 'Binding disabled · right-click again to restore';
        if (monitorLat) monitorLat.textContent = 'SKIPPED';
        playTick(240, 0.02, 0.03);
        return;
      }
      const info = ACTIONS[code] || [code, '自定义动作'];
      if (monitorKey) monitorKey.textContent = info[0];
      if (monitorDesc) monitorDesc.textContent = info[1];
      if (monitorLat) monitorLat.textContent = `${(0.02 + Math.random() * 0.03).toFixed(2)} ms · VSync Ready`;
      if (el) {
        el.classList.add('pressed', 'active');
        setTimeout(() => el.classList.remove('pressed', 'active'), 190);
      }
      playTick(720, 0.02, 0.035);
      if (heroApi && ['R', 'H', 'Tab', 'F6', '1', '2', '0', 'Space', 'WheelUp', 'WheelDown', 'SideUp', 'SideDown'].includes(code)) {
        heroApi.triggerAction(code);
      }
    }

    document.querySelectorAll('[data-bind]').forEach((el) => {
      const code = el.dataset.bind;
      el.addEventListener('click', () => fireBinding(code, el));
      el.addEventListener('contextmenu', (e) => {
        e.preventDefault();
        if (disabledSet.has(code)) disabledSet.delete(code);
        else disabledSet.add(code);
        el.classList.toggle('disabled', disabledSet.has(code));
        fireBinding(code, null);
      });
    });

    // Real physical keyboard listener
    window.addEventListener('keydown', (e) => {
      if (document.getElementById('cmdBackdrop')?.classList.contains('open')) return;
      if (e.target && ['INPUT', 'TEXTAREA'].includes(e.target.tagName)) return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;

      const map = {
        F5: 'F5', F6: 'F6', Tab: 'Tab', '1': '1', '2': '2', '0': '0',
        r: 'R', R: 'R', h: 'H', H: 'H', ' ': 'Space', Escape: 'Esc'
      };
      const code = map[e.key];
      if (!code) return;
      const cap = document.querySelector(`.keycap[data-bind="${code}"]`);
      if (cap) {
        if (code === 'Tab' || code === ' ' || code === 'F5' || code === 'F6') e.preventDefault();
        fireBinding(code, cap);
      }
    });
  }

  /* ==================== Module 5: 40+ Formats & Decoder Pipeline ==================== */
  function initFormatMatrix() {
    const FORMATS = [
      { ext: 'JPEG', cat: 'nextgen', pipe: 'Rust image SIMD', color: 'ICC / EXIF Orient' },
      { ext: 'PNG / APNG', cat: 'anim', pipe: 'Native png crate + Premul Alpha', color: 'True Alpha=0' },
      { ext: 'WebP (静/动)', cat: 'anim', pipe: 'image-webp 原生帧流解码', color: '60fps 帧步进' },
      { ext: 'GIF', cat: 'anim', pipe: '逐帧内存缓冲零盘占用', color: 'Space 播停' },
      { ext: 'JPEG XL (.jxl)', cat: 'nextgen', pipe: 'jxl-oxide 纯 Rust 原生解码', color: '广色域 / HDR' },
      { ext: 'AVIF', cat: 'nextgen', pipe: 'Win11 WIC 硬件扩展兜底', color: '10-bit 色彩' },
      { ext: 'HEIC / HEIF', cat: 'nextgen', pipe: 'Win11 WIC Apple 实况静态直出', color: 'EXIF 自动旋正' },
      { ext: 'SVG / SVGZ', cat: 'design', pipe: 'resvg 高精度矢量光栅化', color: '无限清晰缩放' },
      { ext: 'PSD / PSB', cat: 'design', pipe: '原生复合层直读', color: '设计师预览' },
      { ext: 'OpenEXR (.exr)', cat: 'design', pipe: '32-bit 线性 HDR 解码', color: '高动态色调映射' },
      { ext: 'HDR (Radiance)', cat: 'design', pipe: 'RGBE 浮点曝光映射', color: '环境光贴图' },
      { ext: 'DDS / TGA', cat: 'design', pipe: '游戏纹理直出管线', color: 'BCn / Alpha' },
      { ext: 'QOI / TIFF', cat: 'design', pipe: '无损高位深原生解码', color: '16-bit 精度' },
      { ext: 'CR2 / CR3', cat: 'raw', pipe: '相机 RAW 嵌入式全片/WIC', color: 'EXIF 镜头参数' },
      { ext: 'NEF / ARW', cat: 'raw', pipe: 'Nikon / Sony RAW 快速通道', color: '无损只读' },
      { ext: 'DNG / RAF / ORF', cat: 'raw', pipe: '通用数字负片直读', color: 'ICC 色彩管理' },
      { ext: 'BMP / ICO / CUR', cat: 'design', pipe: 'Win32 图标与位图零失真', color: '像素 1:1' },
      { ext: 'PNM / Farbfeld', cat: 'design', pipe: '科研与无损中间格式', color: '原片直出' },
      { ext: 'ZIP / CBZ', cat: 'archive', pipe: 'zip 内存流无解压直看漫画包', color: '零临时文件' },
      { ext: '> 8192px 巨图', cat: 'design', pipe: '4096×4096 GPU 自动分块渲染', color: '实测 2048×20000' }
    ];

    const wall = document.getElementById('formatWall');
    const pipeNodes = [
      document.getElementById('pipe1'),
      document.getElementById('pipe2'),
      document.getElementById('pipe3'),
      document.getElementById('pipe4')
    ];
    const p2Sub = document.getElementById('pipe2Sub');
    const p3Sub = document.getElementById('pipe3Sub');

    if (!wall) return;

    function highlightFormat(f, chip) {
      wall.querySelectorAll('.fmt-chip').forEach((c) => c.classList.remove('active'));
      chip?.classList.add('active');
      if (p2Sub) p2Sub.textContent = f.pipe;
      if (p3Sub) p3Sub.textContent = f.color;
      pipeNodes.forEach((n, idx) => {
        if (!n) return;
        n.classList.remove('lit');
        setTimeout(() => n.classList.add('lit'), idx * 55);
      });
    }

    FORMATS.forEach((f, i) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'fmt-chip';
      btn.dataset.cat = f.cat;
      btn.textContent = f.ext;
      btn.addEventListener('click', () => { highlightFormat(f, btn); playTick(680); });
      btn.addEventListener('mouseenter', () => highlightFormat(f, btn));
      wall.appendChild(btn);
      if (i === 4) highlightFormat(f, btn);
    });

    document.querySelectorAll('.fmt-filter').forEach((fbtn) => {
      fbtn.addEventListener('click', () => {
        const cat = fbtn.dataset.cat;
        document.querySelectorAll('.fmt-filter').forEach((b) => b.classList.toggle('active', b === fbtn));
        wall.querySelectorAll('.fmt-chip').forEach((c) => {
          const match = cat === 'all' || c.dataset.cat === cat;
          c.classList.toggle('dimmed', !match);
        });
        playTick(600);
      });
    });
  }

  /* ==================== Theme, Language, Command Palette & Scroll Reveal ==================== */
  function applyI18n(lang) {
    curLang = lang;
    const dict = I18N[lang];
    document.documentElement.lang = lang === 'zh' ? 'zh-CN' : 'en';
    document.querySelectorAll('[data-i18n]').forEach((el) => {
      const key = el.dataset.i18n;
      if (dict[key]) el.textContent = dict[key];
    });
    const vp = document.getElementById('desktopViewport');
    if (vp) vp.setAttribute('data-drop-label', dict.drop_label);
    const cmdIn = document.getElementById('cmdInput');
    if (cmdIn) cmdIn.placeholder = dict.cmd_placeholder;
    const langBtn = document.getElementById('btnLang');
    if (langBtn) langBtn.textContent = lang === 'zh' ? 'EN' : '中文';
    syncNavButtons();
  }

  function syncNavButtons() {
    const themeBtn = document.getElementById('btnTheme');
    if (themeBtn) {
      themeBtn.textContent = isLightTheme ? I18N[curLang].theme_light : I18N[curLang].theme_dark;
    }
    const sfxBtn = document.getElementById('btnSfx');
    if (sfxBtn) {
      sfxBtn.textContent = sfxEnabled ? `🔊 ${I18N[curLang].sfx_on}` : `🔇 ${I18N[curLang].sfx_off}`;
      sfxBtn.classList.toggle('active', sfxEnabled);
    }
  }

  function initCommandPalette(setThemeFn) {
    const backdrop = document.getElementById('cmdBackdrop');
    const input = document.getElementById('cmdInput');
    const list = document.getElementById('cmdList');
    if (!backdrop || !input || !list) return;

    const COMMANDS = [
      { label: '跳转 · 实时桌面沙盒 / Live Desktop Sandbox', kbd: '01', run: () => document.getElementById('sandbox')?.scrollIntoView({ behavior: 'smooth' }) },
      { label: '跳转 · 液态玻璃光学实验台 / Liquid Glass Optical Bench', kbd: '02', run: () => document.getElementById('optics')?.scrollIntoView({ behavior: 'smooth' }) },
      { label: '跳转 · 零文件占用删图实验 / Zero File-Lock Lab', kbd: '03', run: () => document.getElementById('filelock')?.scrollIntoView({ behavior: 'smooth' }) },
      { label: '跳转 · 全键鼠热键交互矩阵 / Key & Mouse Matrix', kbd: '04', run: () => document.getElementById('inputlab')?.scrollIntoView({ behavior: 'smooth' }) },
      { label: '跳转 · 40+ 格式解码与基准 / Formats & Benchmarks', kbd: '05', run: () => document.getElementById('formats')?.scrollIntoView({ behavior: 'smooth' }) },
      { label: '切换主题 · 深空钛晶 / 陶瓷明光 (Toggle Theme)', kbd: 'T', run: () => setThemeFn(!isLightTheme) },
      { label: '切换语言 · 简体中文 / English (Switch Language)', kbd: 'L', run: () => applyI18n(curLang === 'zh' ? 'en' : 'zh') },
      { label: '切换触感音效 · Tactile Micro-SFX', kbd: 'S', run: () => { sfxEnabled = !sfxEnabled; syncNavButtons(); playTick(780); } },
      { label: '下载 Zero v1.0.0 Windows 11 便携版 (.zip)', kbd: 'DL', run: () => { window.location.href = 'https://github.com/yinyues2/zero/releases/latest/download/Zero-v1.0.0-win11-x64.zip'; } },
      { label: '打开 GitHub 开源仓库 (yinyues2/zero)', kbd: 'GH', run: () => window.open('https://github.com/yinyues2/zero', '_blank', 'noopener') }
    ];

    let selIdx = 0;
    let filtered = COMMANDS;

    function renderList() {
      const q = input.value.trim().toLowerCase();
      filtered = COMMANDS.filter((c) => c.label.toLowerCase().includes(q));
      selIdx = Math.min(selIdx, Math.max(0, filtered.length - 1));
      list.innerHTML = '';
      filtered.forEach((cmd, i) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'cmd-item' + (i === selIdx ? ' selected' : '');
        b.innerHTML = `<span>${cmd.label}</span><kbd>${cmd.kbd}</kbd>`;
        b.addEventListener('click', () => { closePalette(); cmd.run(); playTick(760); });
        list.appendChild(b);
      });
    }

    function openPalette() {
      backdrop.classList.add('open');
      input.value = '';
      selIdx = 0;
      renderList();
      setTimeout(() => input.focus(), 20);
      playTick(720);
    }

    function closePalette() {
      backdrop.classList.remove('open');
    }

    document.getElementById('btnCmdK')?.addEventListener('click', openPalette);
    backdrop.addEventListener('click', (e) => { if (e.target === backdrop) closePalette(); });
    input.addEventListener('input', renderList);
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') { closePalette(); }
      else if (e.key === 'ArrowDown') { e.preventDefault(); selIdx = (selIdx + 1) % Math.max(1, filtered.length); renderList(); }
      else if (e.key === 'ArrowUp') { e.preventDefault(); selIdx = (selIdx + filtered.length - 1) % Math.max(1, filtered.length); renderList(); }
      else if (e.key === 'Enter' && filtered[selIdx]) { closePalette(); filtered[selIdx].run(); }
    });

    window.addEventListener('keydown', (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        if (backdrop.classList.contains('open')) closePalette();
        else openPalette();
      }
    });
  }

  /* ==================== Bootstrap ==================== */
  document.addEventListener('DOMContentLoaded', () => {
    const ambient = window.ZeroOptics
      ? new window.ZeroOptics.AmbientPrismField(document.getElementById('ambientCanvas'))
      : null;

    const heroApi = initHeroSandbox();
    const bench = initOpticalBench();
    initFileLockLab();
    initInputMatrix(heroApi);
    initFormatMatrix();

    function setTheme(light) {
      isLightTheme = light;
      document.documentElement.setAttribute('data-theme', light ? 'light' : 'dark');
      ambient?.setTheme(light);
      bench?.setParams({ lightMode: light ? 1 : 0 });
      syncNavButtons();
      playTick(light ? 820 : 580, 0.025);
    }

    document.getElementById('btnTheme')?.addEventListener('click', () => setTheme(!isLightTheme));
    document.getElementById('btnLang')?.addEventListener('click', () => {
      applyI18n(curLang === 'zh' ? 'en' : 'zh');
      playTick(700);
    });
    document.getElementById('btnSfx')?.addEventListener('click', () => {
      sfxEnabled = !sfxEnabled;
      syncNavButtons();
      playTick(760, 0.024);
    });

    document.getElementById('btnCopyCli')?.addEventListener('click', async () => {
      const code = document.getElementById('cliCode')?.textContent || '';
      try {
        await navigator.clipboard.writeText(code);
        const b = document.getElementById('btnCopyCli');
        const old = b.textContent;
        b.textContent = I18N[curLang].btn_copied;
        playTick(860);
        setTimeout(() => { b.textContent = old; }, 1500);
      } catch (_) {}
    });

    initCommandPalette(setTheme);
    applyI18n('zh');

    // Scroll reveal choreography
    const reveals = document.querySelectorAll('.reveal');
    if (typeof IntersectionObserver !== 'undefined') {
      const io = new IntersectionObserver((entries) => {
        entries.forEach((en) => {
          if (en.isIntersecting) {
            en.target.classList.add('in');
            io.unobserve(en.target);
          }
        });
      }, { threshold: 0.08 });
      reveals.forEach((r) => io.observe(r));
    } else {
      reveals.forEach((r) => r.classList.add('in'));
    }
  });
})();
