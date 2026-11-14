/* Noctave Sky: editable sound-design workspace. UI state only; no audio DSP. */
(function () {
  'use strict';
  window.SkyViews = window.SkyViews || {};
  window.SkyActions = window.SkyActions || {};
  const esc = value => String(value ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const clone = value => JSON.parse(JSON.stringify(value));
  const icon = (name, size = 18) => window.Sky?.icon(name, size) || '';
  const definitions = {
    focus: { name: 'Guitar Focus', category: 'Shape', icon: 'sliders', hint: 'Pre-drive trim sets the level entering distortion. The track fader sets the level after effects.', groups: [ ['Low end & body', ['lowCut', 'bodyCenter', 'bodyGain']], ['Definition & level', ['definition', 'inputTrim', 'mix']] ], controls: {
      lowCut: ['Low cut', 'Hz', 30, 200, 1], bodyCenter: ['Body center', 'Hz', 150, 700, 1], bodyGain: ['Body gain', 'dB', -9, 3, .1], definition: ['Definition', '%', 0, 100, 1], inputTrim: ['Pre-drive trim', 'dB', -18, 6, .1], mix: ['Wet mix', '%', 0, 100, 1]
    }, defaults: { lowCut: 75, bodyCenter: 320, bodyGain: -4, definition: 45, inputTrim: -6, mix: 100 }, presets: {
      'Shoegaze Separation': { lowCut: 75, bodyCenter: 340, bodyGain: -4, definition: 45, inputTrim: -6, mix: 100 },
      'Tight Foundation': { lowCut: 95, bodyCenter: 280, bodyGain: -4.5, definition: 65, inputTrim: -5, mix: 100 },
      'Pick Separation': { lowCut: 110, bodyCenter: 260, bodyGain: -5, definition: 75, inputTrim: -5, mix: 100 },
      'Open Layers': { lowCut: 65, bodyCenter: 380, bodyGain: -2.5, definition: 35, inputTrim: -3, mix: 100 },
      'Clean Chime': { lowCut: 55, bodyCenter: 350, bodyGain: -1.5, definition: 30, inputTrim: 0, mix: 100 },
      'Warm Definition': { lowCut: 70, bodyCenter: 300, bodyGain: -3, definition: 55, inputTrim: -4, mix: 100 }
    } },
    denoise: { name: 'Guitar Denoise', category: 'Clean up', icon: 'shield', hint: 'Start gently. A high noise floor can remove quiet sustain; pick protection preserves more of the attack.', groups: [ ['Noise reduction', ['noiseFloor', 'reduction', 'sensitivity']], ['Sustain & blend', ['pickProtect', 'release', 'mix']] ], controls: {
      noiseFloor: ['Noise floor', 'dBFS', -100, -25, 1], reduction: ['Reduction', 'dB', 0, 30, .5], sensitivity: ['Sensitivity', '×', .5, 3, .05], pickProtect: ['Pick protect', '%', 0, 100, 1], release: ['Release', 'ms', 20, 500, 5], mix: ['Wet mix', '%', 0, 100, 1]
    }, defaults: { noiseFloor: -70, reduction: 16, sensitivity: 1, pickProtect: 80, release: 120, hum: 0, mix: 100 }, presets: {
      'Clean Shoegaze': { noiseFloor: -70, reduction: 14, sensitivity: 1, pickProtect: 90, release: 180, hum: 50, mix: 100 },
      'Tight High Gain': { noiseFloor: -65, reduction: 20, sensitivity: 1.25, pickProtect: 85, release: 90, hum: 50, mix: 100 },
      'Djent Detail': { noiseFloor: -67, reduction: 18, sensitivity: 1.2, pickProtect: 95, release: 70, hum: 50, mix: 100 },
      'Post Rock Sustain': { noiseFloor: -76, reduction: 12, sensitivity: .9, pickProtect: 85, release: 260, hum: 0, mix: 100 },
      'Gentle Clean': { noiseFloor: -80, reduction: 10, sensitivity: .8, pickProtect: 90, release: 220, hum: 0, mix: 100 },
      'Strong Hiss': { noiseFloor: -60, reduction: 24, sensitivity: 1.5, pickProtect: 70, release: 140, hum: 0, mix: 100 }
    } },
    drive: { name: 'Distortion', category: 'Drive', icon: 'wave', hint: 'Drive and Tightness shape clipping. Output sets the volume after clipping; it cannot restore a flattened attack.', groups: [ ['Character', ['drive', 'tightness', 'tone', 'presence']], ['Level & blend', ['gate', 'output', 'mix']] ], controls: {
      drive: ['Drive', 'dB', 0, 48, .5], tightness: ['Tightness', '%', 0, 100, 1], tone: ['Tone', 'Hz', 1200, 16000, 100], presence: ['Presence', '%', 0, 100, 1], gate: ['Gate', 'dB', -80, 0, 1], output: ['Output', 'dB', -24, 12, .5], mix: ['Wet mix', '%', 0, 100, 1]
    }, defaults: { drive: 28, tightness: 65, tone: 6500, presence: 35, gate: -60, output: -6, mix: 100 }, presets: {
      'Glass Wall': { drive: 24, tightness: 35, tone: 7800, presence: 42, gate: -80, output: -7, mix: 90 },
      'Iron Precision': { drive: 34, tightness: 82, tone: 6200, presence: 42, gate: -52, output: -9, mix: 100 },
      'Polyrhythm': { drive: 31, tightness: 98, tone: 7200, presence: 65, gate: -46, output: -9, mix: 100 },
      'Wall of Light': { drive: 36, tightness: 18, tone: 3900, presence: 20, gate: -80, output: -10, mix: 92 },
      'Crescendo': { drive: 20, tightness: 40, tone: 7500, presence: 25, gate: -80, output: -5, mix: 72 },
      'Obsidian': { drive: 40, tightness: 8, tone: 2800, presence: 10, gate: -80, output: -10, mix: 100 },
      'Neon Rhythm': { drive: 25, tightness: 52, tone: 6800, presence: 45, gate: -64, output: -7, mix: 95 }
    } },
    overdrive: { name: 'Overdrive', category: 'Drive', icon: 'wave', hint: 'Bite trims low end and pushes the mids before clipping. A lower Drive can work as a boost before Distortion.', groups: [['Character', ['drive', 'tone', 'bite']], ['Level & blend', ['output', 'mix']]], controls: {
      drive: ['Drive', 'dB', 0, 36, .5], tone: ['Tone', 'Hz', 700, 14000, 100], bite: ['Bite', '%', 0, 100, 1], output: ['Output', 'dB', -24, 12, .5], mix: ['Wet mix', '%', 0, 100, 1]
    }, defaults: { drive: 14, tone: 7000, bite: 40, output: -3, mix: 100 }, presets: {
      'Tight Boost': { drive: 9, tone: 10000, bite: 92, output: -1, mix: 100 },
      'Pick Architect': { drive: 6, tone: 11000, bite: 100, output: 2, mix: 100 },
      'Velvet Bloom': { drive: 24, tone: 3600, bite: 25, output: -6, mix: 90 },
      'Horizon': { drive: 10, tone: 8800, bite: 38, output: -3, mix: 85 },
      'Amber Touch': { drive: 14, tone: 5600, bite: 50, output: -4, mix: 100 },
      'City Lights': { drive: 18, tone: 7800, bite: 65, output: -5, mix: 100 }
    } },
    delay: { name: 'Delay', category: 'Space', icon: 'loop', hint: 'Time sets the echo spacing. Feedback controls how much returns for another repeat; Wet mix controls its level beside the dry guitar.', groups: [['Echo & blend', ['time', 'feedback', 'mix']]], controls: {
      time: ['Time', 'ms', 1, 2000, 1], feedback: ['Feedback', '%', 0, 95, 1], mix: ['Wet mix', '%', 0, 100, 1]
    }, defaults: { time: 300, feedback: 35, mix: 25 }, presets: {
      'Cascading Lines': { time: 480, feedback: 56, mix: 36 },
      'Haze Echo': { time: 360, feedback: 68, mix: 45 }
    } },
    pitch: { name: 'Pitch Shift', category: 'Transpose', icon: 'keyboard', hint: 'Place after Denoise and before drive. A wet mix below 100% blends the original pitch back in; device buffering adds to the effect delay.', groups: [['Transpose & level', ['semitones', 'cents', 'output']], ['Character & blend', ['tonePreserve', 'pickProtect', 'mix']]], controls: {
      semitones: ['Interval', 'st', -24, 12, 1], cents: ['Fine tune', 'ct', -100, 100, 1], output: ['Output', 'dB', -24, 12, .5], tonePreserve: ['Tone preserve', '%', 0, 100, 1], pickProtect: ['Pick protect', '%', 0, 100, 1], mix: ['Wet mix', '%', 0, 100, 1]
    }, defaults: { quality: 'Live', semitones: -12, cents: 0, tonePreserve: 70, pickProtect: 85, output: 0, mix: 100 }, presets: {
      'Clear Octave': { quality: 'Live', semitones: -12, cents: 0, tonePreserve: 70, pickProtect: 85, output: 0, mix: 100 },
      'Drop Tune': { quality: 'Live', semitones: -2, cents: 0, tonePreserve: 45, pickProtect: 95, output: 0, mix: 100 },
      'Baritone': { quality: 'Live', semitones: -5, cents: 0, tonePreserve: 60, pickProtect: 85, output: 0, mix: 100 },
      'Sub Octave': { quality: 'Live', semitones: -24, cents: 0, tonePreserve: 80, pickProtect: 80, output: -3, mix: 100 },
      'Shoegaze Fifth': { quality: 'Live', semitones: -7, cents: 0, tonePreserve: 65, pickProtect: 65, output: -2, mix: 100 },
      'Octave Layer': { quality: 'Live', semitones: -12, cents: 0, tonePreserve: 70, pickProtect: 75, output: -3, mix: 50 }
    } },
    reverb: { name: 'Reverb', category: 'Space', icon: 'cloud', hint: 'Pre-delay leaves room for the initial pick. Keep wet mix lower on an insert than on a shared reverb return.', groups: [ ['Room', ['size', 'damping']], ['Distance & blend', ['predelay', 'mix']] ], controls: {
      size: ['Room size', '%', 0, 100, 1], damping: ['Damping', '%', 0, 100, 1], predelay: ['Pre-delay', 'ms', 0, 200, 1], mix: ['Wet mix', '%', 0, 100, 1]
    }, defaults: { size: 50, damping: 50, predelay: 15, mix: 25 }, presets: {
      'Cloud Cathedral': { size: 92, damping: 62, predelay: 28, mix: 55 },
      'Wide Horizon': { size: 78, damping: 38, predelay: 45, mix: 38 }
    } },
    compressor: { name: 'Compressor', category: 'Dynamics', icon: 'sliders', hint: 'Attack leaves space for the transient. Compare at similar loudness using Makeup, rather than choosing the louder setting.', groups: [['Compression', ['threshold', 'ratio', 'knee']], ['Timing & level', ['attack', 'release', 'makeup']]], controls: {
      threshold: ['Threshold', 'dB', -60, 0, .5], ratio: ['Ratio', ':1', 1, 20, .1], knee: ['Knee', 'dB', 0, 24, .5], attack: ['Attack', 'ms', .1, 100, .1], release: ['Release', 'ms', 10, 2000, 5], makeup: ['Makeup', 'dB', -12, 24, .5]
    }, defaults: { threshold: -18, ratio: 4, attack: 10, release: 120, knee: 6, makeup: 0 }, presets: {
      'Pick Control': { threshold: -16, ratio: 3, attack: 15, release: 90, knee: 4, makeup: 2 },
      'Sustain Bed': { threshold: -24, ratio: 3.5, attack: 25, release: 280, knee: 9, makeup: 4 }
    } },
    limiter: { name: 'Limiter', category: 'Dynamics', icon: 'shield', hint: 'This native limiter controls sample peaks. Leave extra headroom when the mix will be encoded or processed again.', groups: [['Output protection', ['ceiling', 'release']]], controls: {
      ceiling: ['Ceiling', 'dB', -24, 0, .1], release: ['Release', 'ms', 10, 2000, 5]
    }, defaults: { ceiling: -1, release: 80 }, presets: { 'Peak Guard': { ceiling: -1, release: 100 }, 'Soft Landing': { ceiling: -3, release: 220 } } },
    eq: { name: 'Parametric EQ', category: 'Shape', icon: 'sliders', hint: 'Select a band, then adjust its frequency, gain and width. Bypassing a band keeps its values.', groups: [['Selected band', ['frequency', 'gain', 'q']]], controls: {
      frequency: ['Frequency', 'Hz', 20, 20000, 1], gain: ['Gain', 'dB', -24, 24, .1], q: ['Q', '', .1, 18, .05]
    }, defaults: { frequency: 310, gain: -1.5, q: .8, band: 2, bandEnabled: true, filter: 'Bell' }, presets: {
      'Cleanup': { frequency: 310, gain: -1.5, q: .8, band: 2, bandEnabled: true, filter: 'Bell' },
      'Rhythm Clarity': { frequency: 300, gain: -3, q: 1, band: 3, bandEnabled: true, filter: 'Bell' },
      'Open Skyline': { frequency: 250, gain: -2, q: 1, band: 3, bandEnabled: true, filter: 'Bell' }
    } }
  };

  function kindOf(effect) {
    if (definitions[effect.id]) return effect.id;
    const name = effect.name.toLowerCase();
    return name.includes('denoise') ? 'denoise' : name.includes('focus') ? 'focus' : name.includes('distortion') ? 'drive' : name.includes('overdrive') ? 'overdrive' : name.includes('delay') ? 'delay' : name.includes('pitch') ? 'pitch' : name.includes('compressor') ? 'compressor' : name.includes('limiter') ? 'limiter' : name.includes('reverb') ? 'reverb' : name.includes('eq') ? 'eq' : null;
  }
  function initialise(state) {
    state.soundParams = state.soundParams || {};
    state.effects = state.effects || [];
    state.effects.forEach(effect => {
      const kind = kindOf(effect), def = definitions[kind];
      if (!def) return;
      if (kind === 'reverb' && effect.preset === 'Open sky') effect.preset = 'Wide Horizon';
      if (!state.soundParams[effect.id]) state.soundParams[effect.id] = clone(def.presets[effect.preset] || def.defaults);
    });
    if (!state.effects.find(e => e.id === state.effect)) state.effect = state.effects[0]?.id;
    return state;
  }
  const autoBypass = (effect, state) => {
    const kind = kindOf(effect), p = state.soundParams?.[effect.id];
    return !!(state.recording && effect.enabled && (kind === 'denoise' || (kind === 'pitch' && p && (p.semitones !== 0 || p.cents !== 0))));
  };
  const displayNumber = value => Number.isInteger(+value) ? String(+value) : (+value).toFixed(2).replace(/0+$/, '').replace(/\.$/, '');

  function paramControl(effect, key, params, def) {
    const [label, unit, min, max, step] = def.controls[key];
    const value = params[key] ?? def.defaults[key], progress = 100 * (value - min) / (max - min);
    const id = `sound-${effect.id}-${key}`;
    return `<div class="sound-control" data-sound-control="${esc(key)}">
      <div class="sound-control-top"><label for="${id}">${label}</label><span class="sound-number"><input id="${id}-number" type="number" value="${value}" min="${min}" max="${max}" step="${step}" aria-label="${label}" data-action="sound-param" data-effect="${esc(effect.id)}" data-param="${key}"><span>${unit}</span></span></div>
      <input id="${id}" class="sound-range" type="range" min="${min}" max="${max}" step="${step}" value="${value}" style="--range-progress:${progress}%" aria-label="${label}" data-action="sound-param" data-effect="${esc(effect.id)}" data-param="${key}">
    </div>`;
  }

  function responseGraphic(kind, params) {
    const w = 540, h = 220, x0 = 38, y0 = 24, pw = 478, ph = 164;
    const X = f => x0 + Math.log(f / 20) / Math.log(1000) * pw;
    const Y = d => y0 + ph / 2 - d * ph / 36;
    const isSpectral = ['focus', 'eq', 'denoise', 'pitch'].includes(kind), isDrive = ['drive', 'overdrive'].includes(kind), isDynamics = ['compressor', 'limiter'].includes(kind);
    const echoWindow = kind === 'delay' ? Math.max(1000, Math.min(8000, params.time * 4)) : 1000;
    let lines = isSpectral ? [60, 250, 1000, 4000, 16000].map(f => `<line x1="${X(f)}" y1="${y0}" x2="${X(f)}" y2="${y0 + ph}"/><text x="${X(f)}" y="210" text-anchor="middle">${f >= 1000 ? f / 1000 + 'k' : f}</text>`).join('') : [0, .25, .5, .75, 1].map((t, i) => `<line x1="${x0 + pw * t}" y1="${y0}" x2="${x0 + pw * t}" y2="${y0 + ph}"/>${isDrive || isDynamics || kind === 'delay' ? `<text x="${x0 + pw * t}" y="210" text-anchor="middle">${isDrive ? ['−1', '−0.5', '0', '+0.5', '+1'][i] : isDynamics ? -60 + t * 60 : Math.round(echoWindow * t)}</text>` : ''}`).join('');
    lines += [-12, 0, 12].map(d => `<line x1="${x0}" y1="${Y(d)}" x2="${x0 + pw}" y2="${Y(d)}"/>${isSpectral ? `<text x="28" y="${Y(d) + 4}" text-anchor="end">${d > 0 ? '+' : ''}${d}</text>` : ''}`).join('');
    let path = '', title = 'Configured response', area = '', extra = '';
    for (let i = 0; i <= 150; i++) {
      const x = x0 + pw * i / 150, f = 20 * Math.pow(1000, i / 150);
      let db = 0;
      if (kind === 'focus') {
        db = -10 * Math.log10(1 + Math.pow(params.lowCut / f, 4));
        db += params.bodyGain * Math.exp(-Math.pow(Math.log(f / params.bodyCenter) / .7, 2));
        db += params.definition / 100 * 4 / (1 + Math.pow(1500 / f, 3));
        db = (db + params.inputTrim) * params.mix / 100;
      } else if (kind === 'eq') {
        db = params.bandEnabled ? params.gain * Math.exp(-Math.pow(Math.log(f / params.frequency) * Math.max(.6, params.q), 2)) : 0;
      } else if (kind === 'denoise') {
        db = -params.reduction * .45 * (1 - params.pickProtect / 230) * (.56 + .24 * Math.sin(i * .11));
        if (params.hum > 0) db -= params.reduction * .5 * Math.exp(-Math.pow(Math.log(f / params.hum) / .1, 2));
      } else if (isDrive) {
        const v = (i / 150 - .5) * 2, driven = Math.tanh(v * (1 + params.drive / 7));
        db = driven * 13;
      } else if (kind === 'reverb') {
        const t = i / 150, start = params.predelay / 700;
        db = t < start ? 0 : (Math.sin((t - start) * 170) * (1 - params.damping / 180)) * 15 * Math.exp(-(t - start) * (6 - params.size / 22));
      } else if (kind === 'delay') {
        const time = i / 150 * echoWindow;
        db = 0;
        for (let repeat = 0; repeat < 8; repeat++) db += 15 * Math.pow(params.feedback / 100, repeat) * (repeat ? params.mix / 100 : 1) * Math.exp(-Math.pow((time - repeat * params.time) / 25, 2));
      } else if (kind === 'pitch') {
        const ratio = Math.pow(2, (params.semitones + params.cents / 100) / 12), root = 220 * ratio;
        db = -16;
        for (let harmonic = 1; harmonic < 9; harmonic++) db += 30 / Math.sqrt(harmonic) * Math.exp(-Math.pow(Math.log(f / (root * harmonic)) / .035, 2));
      } else if (isDynamics) {
        const input = -60 + i / 150 * 60;
        const output = kind === 'limiter' ? Math.min(input, params.ceiling) : (input > params.threshold ? params.threshold + (input - params.threshold) / params.ratio : input) + params.makeup;
        db = (output + 60) / 60 * 36 - 18;
      }
      path += `${i ? 'L' : 'M'}${x.toFixed(2)},${Math.max(y0 + 2, Math.min(y0 + ph - 2, Y(db))).toFixed(2)} `;
    }
    area = `${path} L${x0 + pw},${y0 + ph} L${x0},${y0 + ph} Z`;
    if (kind === 'focus') {
      extra = `<g class="sound-graph-zones"><text x="108" y="40" text-anchor="middle">LOW END</text><text x="258" y="40" text-anchor="middle">BODY</text><text x="440" y="40" text-anchor="middle">DEFINITION</text></g><circle class="sound-curve-point" cx="${X(params.bodyCenter)}" cy="${Math.max(28, Math.min(180, Y(params.inputTrim + params.bodyGain)))}" r="5"/>`;
    }
    if (kind === 'denoise') title = 'Reduction shape';
    if (isDrive) title = 'Clipping character';
    if (kind === 'reverb') title = 'Room & reflection sketch';
    if (kind === 'delay') title = 'Echo spacing sketch';
    if (kind === 'pitch') title = 'Harmonic transpose sketch';
    if (isDynamics) title = 'Dynamics response sketch';
    const axis = isDrive ? 'Input → output' : isDynamics ? 'Input level · dB → output' : kind === 'reverb' ? 'Early reflections → tail' : kind === 'delay' ? 'Time · ms' : kind === 'pitch' ? 'Example tone · A3 transposed' : 'Frequency · Hz';
    return `<div class="sound-visual-top"><span class="eyebrow">${title}</span><span class="sound-visual-mode">Configuration</span></div>
      <svg class="sound-response" viewBox="0 0 ${w} ${h}" role="img" aria-label="Illustration of the selected effect configuration, not a live audio analyzer"><g class="sound-graph-grid">${lines}</g><path class="sound-curve-area" d="${area}"/><line class="sound-neutral-line" x1="${x0}" y1="${isDynamics ? y0 + ph : Y(0)}" x2="${x0 + pw}" y2="${isDynamics ? y0 : Y(0)}"/><path class="sound-curve" d="${path}"/>${extra}</svg>
      <div class="sound-visual-bottom"><span>${axis}</span><span>Control sketch · not a live analyzer</span></div>`;
  }

  function eqExtras(effect, params) {
    if (kindOf(effect) !== 'eq') return '';
    return `<div class="sound-eq-bands" aria-label="EQ band"><span class="eyebrow">Band</span>${Array.from({ length: 8 }, (_, i) => `<button class="sound-band ${params.band === i + 1 ? 'is-selected' : ''}" data-action="sound-band" data-effect="${esc(effect.id)}" data-value="${i + 1}" aria-pressed="${params.band === i + 1}">${i + 1}</button>`).join('')}</div><div class="sound-eq-options"><select aria-label="EQ filter type" data-action="sound-filter" data-effect="${esc(effect.id)}">${['High-pass', 'Low shelf', 'Bell', 'High shelf', 'Low-pass'].map(f => `<option ${params.filter === f ? 'selected' : ''}>${f}</option>`).join('')}</select><label><input type="checkbox" data-action="sound-band-toggle" data-effect="${esc(effect.id)}" ${params.bandEnabled ? 'checked' : ''}> Band enabled</label></div>`;
  }

  function pitchExtras(effect, params, state) {
    if (kindOf(effect) !== 'pitch') return '';
    const rate = Number(state.sampleRate) || 48000, latency = { Quick: 1280, Live: 2304, Detail: 4096 };
    const active = params.mix > 0 && Math.abs(params.semitones + params.cents / 100) > .00001;
    const delay = active ? (latency[params.quality || 'Live'] / rate * 1000).toFixed(1) : '0';
    return `<section class="sound-pitch-quality"><div class="sound-pitch-quality-label"><strong>Quality & monitoring delay</strong><span><b>${delay} ms</b> effect delay</span></div><div class="sound-pitch-modes" role="group" aria-label="Pitch shift processing quality">${['Quick', 'Live', 'Detail'].map(mode => `<button class="${params.quality === mode ? 'is-selected' : ''}" data-action="sound-quality" data-effect="${esc(effect.id)}" data-value="${mode}" aria-pressed="${params.quality === mode}"><span>${mode}</span><small>${(latency[mode] / rate * 1000).toFixed(1)} ms</small></button>`).join('')}</div><small>Device buffering adds more delay. Quick is faster; Live keeps more chord detail.</small></section>`;
  }

  function recipePreview(state) {
    if (!state.soundRecipe) return '';
    return `<div class="sound-confirm-backdrop"><section class="sound-recipe-preview" role="dialog" aria-modal="true" aria-labelledby="sound-recipe-title"><div class="row spread"><span class="sound-recipe-icon">${icon('guitar', 24)}</span><button class="icon-btn" data-action="sound-recipe-cancel" aria-label="Close recipe preview">${icon('close')}</button></div><span class="eyebrow">TONE RECIPE</span><h2 id="sound-recipe-title">Shoegaze Clarity</h2><ol><li><span>01</span><div><strong>Guitar Focus</strong><small>Shoegaze Separation</small></div></li><li><span>02</span><div><strong>Distortion</strong><small>Glass Wall</small></div></li><li><span>03</span><div><strong>Parametric EQ</strong><small>Low-mid cleanup</small></div></li></ol><div class="sound-recipe-change">Replaces the current <strong>${state.effects.length}-effect rack</strong> with these 3 effects. The source audio stays preserved. You can undo the rack change.</div><div class="row sound-recipe-actions"><button class="btn" data-action="sound-recipe-cancel">Keep current rack</button><button class="btn primary" data-action="sound-recipe-confirm">Replace with 3 effects</button></div></section></div>`;
  }

  window.SkyViews.sound = function (state) {
    initialise(state);
    const effect = state.effects.find(e => e.id === state.effect), kind = effect && kindOf(effect), def = definitions[kind];
    const tracks = window.Sky?.tracks || [], track = window.Sky.currentTarget?.() || (Array.isArray(tracks) ? tracks.find(t => t.id === state.selected) : null);
    const trackName = track?.name || 'Selected track', inputSource = track?.source || 'Audio / instrument', outputRoute = track?.out || 'Master', params = effect ? state.soundParams[effect.id] : {};
    const chain = state.effects.map((fx, index) => {
      const k = kindOf(fx), d = definitions[k], selected = fx.id === state.effect, temporary = autoBypass(fx, state);
      return `<div class="sound-chain-step"><div class="sound-node ${selected ? 'is-selected' : ''} ${!fx.enabled ? 'is-bypassed' : ''}"><button class="sound-node-open" data-action="sound-select" data-effect="${esc(fx.id)}" aria-pressed="${selected}"><span class="sound-node-category"><span class="mono">${String(index + 1).padStart(2, '0')}</span>${d?.category || 'Effect'}</span><strong>${esc(fx.name)}</strong><span class="sound-node-preset">${temporary ? 'Recording bypass' : !fx.enabled ? 'Bypassed · settings kept' : esc(fx.preset)}</span></button><button class="sound-node-power ${fx.enabled ? 'is-on' : ''}" data-action="sound-toggle" data-effect="${esc(fx.id)}" aria-label="${fx.enabled ? 'Bypass' : 'Enable'} ${esc(fx.name)}" aria-pressed="${!!fx.enabled}">${icon('power', 14)}</button><div class="sound-node-reorder"><button data-action="sound-move" data-effect="${esc(fx.id)}" data-direction="-1" ${index === 0 ? 'disabled' : ''} aria-label="Move ${esc(fx.name)} earlier">${icon('chevron-left', 12)}</button><span>move</span><button data-action="sound-move" data-effect="${esc(fx.id)}" data-direction="1" ${index === state.effects.length - 1 ? 'disabled' : ''} aria-label="Move ${esc(fx.name)} later">${icon('chevron-right', 12)}</button></div></div>${index < state.effects.length - 1 ? `<span class="sound-chain-arrow">${icon('arrow-right', 14)}</span>` : ''}</div>`;
    }).join('');
    const presetOptions = def ? Object.keys(def.presets) : [];
    const editor = def ? `<section class="sound-editor panel ${!effect.enabled ? 'sound-editor-bypassed' : ''}"><header class="sound-editor-header"><div class="sound-editor-title"><span class="sound-effect-mark">${icon(def.icon, 24)}</span><div><div class="sound-effect-name">${def.name}<span class="tag sound-effect-status">${autoBypass(effect, state) ? 'Recording bypass' : effect.enabled ? 'Enabled' : 'Bypassed'}</span></div></div></div><div class="sound-editor-actions"><label class="sound-preset-label"><span class="eyebrow">PRESET</span><select class="sound-editor-presets" aria-label="${def.name} preset" data-action="sound-preset" data-effect="${esc(effect.id)}">${!presetOptions.includes(effect.preset) ? `<option selected>${esc(effect.preset || 'Custom settings')}</option>` : ''}${presetOptions.map(p => `<option ${effect.preset === p ? 'selected' : ''}>${esc(p)}</option>`).join('')}</select></label><button class="btn ghost sound-reset" data-action="sound-reset" data-effect="${esc(effect.id)}" title="Reset to factory defaults">Reset</button></div></header><div class="sound-editor-body"><div class="sound-visual-column"><div class="sound-visual" data-sound-visual>${responseGraphic(kind, params)}</div></div><div class="sound-controls">${eqExtras(effect, params)}${pitchExtras(effect, params, state)}${def.groups.map(([heading, keys]) => `<section class="sound-control-group"><h3>${heading}</h3><div class="sound-control-grid ${keys.length === 4 ? 'sound-control-grid-four' : ''}">${keys.map(key => paramControl(effect, key, params, def)).join('')}</div></section>`).join('')}${kind === 'denoise' ? `<div class="sound-hum"><span>Hum filter</span><div role="group" aria-label="Hum filter frequency">${[0, 50, 60].map(v => `<button class="${params.hum === v ? 'is-selected' : ''}" data-action="sound-hum" data-effect="${esc(effect.id)}" data-value="${v}" aria-pressed="${params.hum === v}">${v === 0 ? 'Off' : v + ' Hz'}</button>`).join('')}</div><small>Choose manually</small></div>` : ''}</div></div><footer class="sound-editor-footer"><span class="sound-help-icon">i</span><p>${autoBypass(effect, state) ? 'Temporarily bypassed while recording. Your saved settings stay editable and are used for export.' : def.hint}</p>${!effect.enabled ? '<span class="sound-bypass-note">Dry signal · settings retained</span>' : ''}</footer></section>` : `<section class="sound-empty panel"><h2>Effects</h2><p>No effects on this track. Drag an effect from Library or add one below.</p><button class="btn primary" data-action="open-library" data-kind="effects">Add effect</button></section>`;
    return `<div class="sound-view"><header class="sound-page-header"><h1>${esc(trackName)}<span> / Effects</span></h1><div class="sound-header-actions">${state.soundUndo ? `<button class="btn ghost" data-action="sound-recipe-undo">${icon('undo', 15)} Undo rack change</button>` : ''}<button class="btn" data-action="sound-recipe-preview">${icon('guitar', 16)} Tone recipes</button><button class="btn primary" data-action="open-library" data-kind="effects">${icon('plus', 16)} Add effect</button></div></header><section class="sound-chain-panel panel" aria-label="Ordered guitar signal chain"><div class="sound-chain-heading"><div class="row"><span class="eyebrow">SIGNAL CHAIN</span><span class="sound-chain-count">${state.effects.length} effects</span></div><div class="sound-route"><span>${esc(inputSource)}</span>${icon('arrow-right', 12)}<strong>${esc(trackName)}</strong>${icon('arrow-right', 12)}<span>${esc(outputRoute)}</span></div></div><div class="sound-chain-flow">${chain}<button class="sound-add-slot" data-action="open-library" data-kind="effects" aria-label="Add an effect at the end of the chain">${icon('plus', 18)}<span>Add</span></button><span class="sound-chain-end">${icon('arrow-right', 14)}<span>Output</span></span></div></section>${editor}${recipePreview(state)}</div>`;
  };

  const state = () => initialise(window.Sky.state);
  const find = (s, id) => s.effects.find(e => e.id === id);
  const rerender = () => window.Sky.render();
  const syncTargetNames = s => { const target = window.Sky.currentTarget?.() || window.Sky.tracks?.find(t => t.id === s.selected); if (target) target.fx = s.effects.map(e => e.name); };
  window.SkyActions['sound-select'] = el => { const s = state(); s.effect = el.dataset.effect; rerender(); };
  window.SkyActions['sound-toggle'] = el => { const s = state(), fx = find(s, el.dataset.effect); if (!fx) return; fx.enabled = !fx.enabled; rerender(); };
  window.SkyActions['sound-move'] = el => { const s = state(), index = s.effects.findIndex(e => e.id === el.dataset.effect), target = index + Number(el.dataset.direction); if (index < 0 || target < 0 || target >= s.effects.length) return; const [fx] = s.effects.splice(index, 1); s.effects.splice(target, 0, fx); syncTargetNames(s); rerender(); };
  window.SkyActions['sound-param'] = (el, event) => {
    const s = state(), fx = find(s, el.dataset.effect); if (!fx) return;
    const def = definitions[kindOf(fx)], key = el.dataset.param, c = def?.controls[key]; if (!c || el.value.trim() === '') return;
    const value = Math.min(c[3], Math.max(c[2], Number(el.value))); if (!Number.isFinite(value)) return;
    s.soundParams[fx.id][key] = value; fx.preset = 'Custom settings';
    if (event?.type === 'input') {
      const parent = el.closest('.sound-control');
      parent?.querySelectorAll('input').forEach(input => { if (input !== el) input.value = value; input.style.setProperty('--range-progress', `${100 * (value - c[2]) / (c[3] - c[2])}%`); });
      const presets = document.querySelector('.sound-editor-presets');
      if (presets) { if (![...presets.options].some(o => o.value === 'Custom settings')) presets.add(new Option('Custom settings', 'Custom settings'), 0); presets.value = 'Custom settings'; }
      const visual = document.querySelector('[data-sound-visual]'); if (visual) visual.innerHTML = responseGraphic(kindOf(fx), s.soundParams[fx.id]);
      return;
    }
    rerender();
  };
  window.SkyActions['sound-preset'] = el => { const s = state(), fx = find(s, el.dataset.effect), def = fx && definitions[kindOf(fx)]; if (!fx || !def?.presets[el.value]) return; s.soundParams[fx.id] = clone(def.presets[el.value]); fx.preset = el.value; rerender(); };
  window.SkyActions['sound-reset'] = el => { const s = state(), fx = find(s, el.dataset.effect); if (!fx) return; s.soundParams[fx.id] = clone(definitions[kindOf(fx)].defaults); fx.preset = 'Factory defaults'; rerender(); };
  window.SkyActions['sound-hum'] = el => { const s = state(), fx = find(s, el.dataset.effect); if (!fx) return; s.soundParams[fx.id].hum = Number(el.dataset.value); fx.preset = 'Custom settings'; rerender(); };
  window.SkyActions['sound-quality'] = el => { const s = state(), fx = find(s, el.dataset.effect); if (!fx || !['Quick', 'Live', 'Detail'].includes(el.dataset.value)) return; s.soundParams[fx.id].quality = el.dataset.value; fx.preset = 'Custom settings'; rerender(); };
  window.SkyActions['sound-band'] = el => { const s = state(), fx = find(s, el.dataset.effect); if (!fx) return; const p = s.soundParams[fx.id]; p.bands = p.bands || {}; p.bands[p.band] = { frequency: p.frequency, gain: p.gain, q: p.q, bandEnabled: p.bandEnabled, filter: p.filter }; const band = Number(el.dataset.value), stored = p.bands[band] || { frequency: [65, 310, 250, 700, 2000, 6000, 12000, 18000][band - 1], gain: band === 2 ? -1.5 : 0, q: band === 2 ? .8 : .707, bandEnabled: band <= 2, filter: band === 1 ? 'High-pass' : band === 8 ? 'Low-pass' : 'Bell' }; Object.assign(p, stored, { band }); rerender(); };
  window.SkyActions['sound-filter'] = el => { const s = state(), fx = find(s, el.dataset.effect); if (!fx) return; s.soundParams[fx.id].filter = el.value; fx.preset = 'Custom settings'; rerender(); };
  window.SkyActions['sound-band-toggle'] = el => { const s = state(), fx = find(s, el.dataset.effect); if (!fx) return; s.soundParams[fx.id].bandEnabled = el.checked; fx.preset = 'Custom settings'; rerender(); };
  window.SkyActions['sound-recipe-preview'] = () => { state().soundRecipe = true; rerender(); };
  window.SkyActions['sound-recipe-cancel'] = () => { state().soundRecipe = false; rerender(); };
  window.SkyActions['sound-recipe-confirm'] = () => {
    const s = state(); s.soundUndo = clone({ effects: s.effects, params: s.soundParams, effect: s.effect });
    s.effects = [{ id: 'focus', name: 'Guitar Focus', preset: 'Shoegaze Separation', enabled: true }, { id: 'drive', name: 'Distortion', preset: 'Glass Wall', enabled: true }, { id: 'eq', name: 'EQ · 8 band', preset: 'Cleanup', enabled: true }];
    s.soundParams.focus = clone(definitions.focus.presets['Shoegaze Separation']); s.soundParams.drive = clone(definitions.drive.presets['Glass Wall']); s.soundParams.eq = clone(definitions.eq.presets.Cleanup); s.effect = 'focus'; s.soundRecipe = false; syncTargetNames(s); rerender(); window.Sky.toast('Shoegaze Clarity applied. You can undo the rack change.');
  };
  window.SkyActions['sound-recipe-undo'] = () => { const s = state(); if (!s.soundUndo) return; const saved = s.soundUndo; s.effects = saved.effects; s.soundParams = saved.params; s.effect = saved.effect; s.soundUndo = null; syncTargetNames(s); rerender(); window.Sky.toast('Previous rack restored, including its settings.'); };
})();
