/* Noctave Sky v2: interactive mixer concept. Values and meters are illustrative. */
(function () {
  'use strict';
  window.SkyViews = window.SkyViews || {};
  window.SkyActions = window.SkyActions || {};
  const defaults = { piano: -5.5, guitar: -8, bass: -6, strings: -10, drums: -4.5, guitarbus: -2, room: -12, master: -1 };
  const defaultPans = { piano: -12, guitar: 24, bass: 0, strings: -24, drums: 0, guitarbus: 0, room: 0, master: 0 };
  const esc = v => String(v == null ? '' : v).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const fmt = n => Number(n) <= -60 ? '−∞' : (Number(n) > 0 ? '+' : '') + Number(n).toFixed(1).replace('-', '−');
  const panLabel = n => Number(n) === 0 ? 'C' : (n < 0 ? 'L ' : 'R ') + Math.abs(Number(n));
  const icon = (name, size) => name === 'arrow-down'
    ? window.Sky.icon('arrow-right', size || 16).replace('<svg ', '<svg style="transform:rotate(90deg)" ')
    : window.Sky.icon(({ layers: 'folder', sparkles: 'spark', x: 'close', info: 'shield' })[name] || name, size || 16);
  function model(state) {
    const m = state.mix = state.mix || {};
    for (const [key, value] of Object.entries({ levels: {}, pans: {}, routes: {}, sends: {}, muted: {}, solo: {}, locks: {}, fx: {}, checked: ['guitar-level', 'piano-eq', 'master-level'], inspector: 'routing', assistantTab: 'recommendations', scope: 'all', range: 'verse', peak: '-6', candidate: 'natural', ab: 'original', added: [] })) {
      if (m[key] == null) m[key] = value;
    }
    if (m.auxSelected && m.trackAtAuxSelect !== state.selected) m.auxSelected = null;
    return m;
  }
  function channels() {
    const tracks = (window.Sky.tracks || []).map(t => ({ ...t, fx: t.fx || [], role: 'track' }));
    return tracks.concat([
      { id: 'guitarbus', name: 'Guitars bus', type: 'BUS', source: 'Group bus', out: 'Master', fx: ['EQ · 8 band', 'Compressor'], role: 'bus' },
      { id: 'room', name: 'Sky room', type: 'RETURN', source: 'Shared space', out: 'Master', fx: ['Reverb · 100% wet'], role: 'return' },
      ...(model(window.Sky.state).added || []),
      { id: 'master', name: 'Master', type: 'MASTER', source: 'Stereo output', out: 'WASAPI · Stereo', fx: ['EQ · 8 band', 'Limiter'], role: 'master' }
    ]);
  }
  function chosen(state) { return channels().find(t => t.id === (model(state).auxSelected || state.selected)) || channels()[0]; }
  function level(m, id) { return m.levels[id] == null ? (defaults[id] == null ? 0 : defaults[id]) : Number(m.levels[id]); }
  function pan(m, id) { return m.pans[id] == null ? (defaultPans[id] || 0) : Number(m.pans[id]); }
  function route(m, c) {
    if (m.routes[c.id]) return m.routes[c.id];
    if (c.id === 'master') return 'hardware';
    const exact = channels().find(x => x.id === c.out || x.name.toLowerCase() === String(c.out).toLowerCase());
    return exact ? exact.id : 'master';
  }
  function routeName(m, c) { const id = route(m, c); return id === 'none' ? 'No output' : id === 'hardware' ? 'Stereo output' : (channels().find(x => x.id === id) || {}).name || 'Master'; }
  function sendList(m, c) {
    if (m.sends[c.id]) return m.sends[c.id];
    const val = { piano: -20, guitar: -16, strings: -18, guitarbus: -24 }[c.id];
    return val == null ? [] : [{ id: 'room', level: val, tap: 'post' }];
  }
  function editableSends(m, c) { return m.sends[c.id] || (m.sends[c.id] = JSON.parse(JSON.stringify(sendList(m, c)))); }
  function createsLoop(m, from, to) {
    const visited = new Set();
    function follows(id) {
      if (id === from) return true;
      if (['master', 'hardware', 'none'].includes(id) || visited.has(id)) return false;
      visited.add(id); const c = channels().find(x => x.id === id); if (!c) return false;
      return follows(route(m, c)) || sendList(m, c).some(s => follows(s.id));
    }
    return follows(to);
  }
  function fxList(m, c) { return m.fx[c.id] || c.fx; }
  function selectedAction(c) { return c.role === 'track' ? 'select-track' : 'mix-select-channel'; }
  function meter(m, c) {
    const db = level(m, c.id);
    const amount = m.muted[c.id] ? 0 : Math.max(3, Math.min(92, 68 + db * 1.4));
    return `<div class="mix-meter" aria-label="Illustrative ${esc(c.name)} level"><i style="height:${amount}%"></i><i style="height:${Math.max(0, amount - (c.role === 'master' ? 4 : 8))}%"></i></div>`;
  }
  function strip(c, state, index) {
    const m = model(state), sel = chosen(state).id === c.id, send = sendList(m, c)[0];
    const fx = fxList(m, c), master = c.role === 'master';
    return `<article class="mix-strip ${sel ? 'is-selected' : ''} ${master ? 'mix-strip-master' : ''} ${m.muted[c.id] ? 'is-muted' : ''}" data-channel="${esc(c.id)}">
      <button class="mix-strip-title" data-action="${selectedAction(c)}" data-id="${esc(c.id)}" aria-pressed="${sel}">
        <span class="mix-strip-kind"><span>${master ? icon('headphones', 14) : c.role === 'bus' ? icon('layers', 14) : c.role === 'return' ? icon('wave', 14) : icon(c.type === 'Audio' || c.id === 'guitar' ? 'wave' : 'keyboard', 14)}</span>${master ? 'OUTPUT' : c.role === 'track' ? String(index + 1).padStart(2, '0') : c.type}</span>
        <strong>${esc(c.name)}</strong><small>${esc(c.source)}</small>
      </button>
      <div class="mix-insert-stack"><span class="mix-label">INSERTS <span>${fx.length}</span></span>${fx.slice(0, 2).map((name, i) => `<button class="mix-insert" data-action="mix-open-effects" data-id="${esc(c.id)}" data-effect="${i}" title="Edit ${esc(name)}">${icon('sliders', 12)}<span>${esc(name)}</span></button>`).join('')}${fx.length > 2 ? `<button class="mix-more-inserts" data-action="mix-open-effects" data-id="${esc(c.id)}">+${fx.length - 2} more</button>` : `<button class="mix-more-inserts" data-action="open-library" data-kind="effects" data-target="${esc(c.id)}">${icon('plus', 12)} Add insert</button>`}</div>
      <div class="mix-strip-send"><span class="mix-label">${master ? 'MONITOR' : 'SENDS'}</span>${master ? `<span class="mix-monitor-label">Stereo ${icon('headphones', 13)}</span>` : `<button class="mix-send-summary" data-action="mix-show-routing" data-id="${esc(c.id)}">${send ? `<span>${esc((channels().find(x => x.id === send.id) || {}).name || send.id)}</span><b>${fmt(send.level)}</b>` : `<span>+ Add send</span>`}</button>`}</div>
      <div class="mix-pan">${master ? `<span class="mix-label">STEREO BALANCE</span><div class="mix-stereo-scope"><span>L</span><i></i><span>R</span></div>` : `<div><span class="mix-label">PAN</span><output data-pan-for="${esc(c.id)}">${panLabel(pan(m, c.id))}</output></div><input type="range" min="-100" max="100" step="1" value="${pan(m, c.id)}" data-action="mix-pan" data-id="${esc(c.id)}" aria-label="${esc(c.name)} pan">`}</div>
      <div class="mix-strip-switches">${master ? `<button class="mix-monitor-button" data-action="mix-master-assistant">Mastering ${icon('chevron-right', 12)}</button>` : `<button data-action="mix-toggle-mute" data-id="${esc(c.id)}" class="${m.muted[c.id] ? 'is-on' : ''}" aria-pressed="${!!m.muted[c.id]}" aria-label="Mute ${esc(c.name)}">M</button><button data-action="mix-toggle-solo" data-id="${esc(c.id)}" class="${m.solo[c.id] ? 'is-on' : ''}" aria-pressed="${!!m.solo[c.id]}" aria-label="Solo ${esc(c.name)}">S</button>`}</div>
      <div class="mix-fader-area"><div class="mix-db-scale"><span>+6</span><span>0</span><span>−12</span><span>−24</span><span>−48</span><span>−∞</span></div><div class="mix-fader-controls"><div class="mix-fader-line"></div><input class="mix-fader" type="range" min="-60" max="6" step="0.1" value="${level(m, c.id)}" data-action="mix-level" data-id="${esc(c.id)}" aria-label="${esc(c.name)} level in decibels"></div>${meter(m, c)}<label class="mix-level-value"><input type="number" min="-60" max="6" step="0.1" value="${level(m, c.id)}" data-level-for="${esc(c.id)}" data-action="mix-level" data-id="${esc(c.id)}" aria-label="${esc(c.name)} level"><span>dB</span></label></div>
      <button class="mix-output" data-action="mix-show-routing" data-id="${esc(c.id)}"><span>${icon('arrow-right', 12)}${esc(routeName(m, c))}</span>${icon('chevron-down', 12)}</button>
    </article>`;
  }
  function selects(c, m) {
    if (c.role === 'master') return `<div class="mix-route-destination"><span class="mix-label">OUTPUT DEVICE</span><strong>WASAPI · Stereo</strong><small>Left 1 / Right 2</small></div>`;
    return `<label class="mix-field"><span>Output</span><select data-action="mix-route" data-id="${esc(c.id)}" aria-label="${esc(c.name)} output"><option value="master" ${route(m, c) === 'master' ? 'selected' : ''}>Master</option>${channels().filter(x => ['bus', 'return'].includes(x.role) && x.id !== c.id).map(x => `<option value="${esc(x.id)}" ${route(m, c) === x.id ? 'selected' : ''}>${esc(x.name)}</option>`).join('')}<option value="none" ${route(m, c) === 'none' ? 'selected' : ''}>No output</option></select></label>`;
  }
  function routingInspector(c, m) {
    const sends = sendList(m, c), available = channels().filter(x => ['bus', 'return'].includes(x.role) && x.id !== c.id && !sends.some(s => s.id === x.id));
    return `<section class="mix-inspector-section"><div class="eyebrow">SIGNAL PATH</div><div class="mix-path"><span class="mix-path-effects">${fxList(m, c).length} inserts</span>${icon('arrow-right', 14)}<span>${esc(routeName(m, c))}</span></div>${selects(c, m)}</section>${c.role === 'master' ? `<section class="mix-inspector-section"><div class="eyebrow">MASTER DELIVERY</div><p class="muted">Analyze loudness, dynamics and output peaks.</p><button class="btn" data-action="mix-master-assistant">Review master ${icon('arrow-right', 14)}</button></section>` : `<section class="mix-inspector-section"><div class="row spread"><div class="eyebrow">SENDS</div><span class="mix-count">${sends.length}</span></div>${sends.length ? sends.map(s => `<div class="mix-send-card"><div class="row spread"><strong>${esc((channels().find(x => x.id === s.id) || {}).name || s.id)}</strong><button class="mix-small-icon" data-action="mix-remove-send" data-id="${esc(c.id)}" data-send="${esc(s.id)}" aria-label="Remove send">${icon('x', 13)}</button></div><div class="mix-send-controls"><input type="range" min="-60" max="0" value="${s.level}" data-action="mix-send-level" data-id="${esc(c.id)}" data-send="${esc(s.id)}" aria-label="Send level"><output>${fmt(s.level)} dB</output></div><div class="mix-tap"><button data-action="mix-send-tap" data-id="${esc(c.id)}" data-send="${esc(s.id)}" data-tap="pre" class="${s.tap === 'pre' ? 'is-on' : ''}">Pre</button><button data-action="mix-send-tap" data-id="${esc(c.id)}" data-send="${esc(s.id)}" data-tap="post" class="${s.tap === 'post' ? 'is-on' : ''}">Post</button><small>${s.tap === 'post' ? 'Follows channel fader' : 'Before fader & pan'}</small></div></div>`).join('') : `<p class="mix-empty-note">No sends. Add a bus or return.</p>`}${available.length ? `<label class="mix-add-send-label">${icon('plus', 14)}<select data-action="mix-add-send" data-id="${esc(c.id)}" aria-label="Add a send"><option value="">Add send…</option>${available.map(x => `<option value="${esc(x.id)}">${esc(x.name)}</option>`).join('')}</select></label>` : `<button class="btn ghost mix-full" data-action="mix-add-return">${icon('plus', 14)} New return</button>`}</section>`}`;
  }
  function channelInspector(c, m) {
    const locks = m.locks[c.id] || {};
    return `<section class="mix-inspector-section"><div class="eyebrow">CHANNEL BALANCE</div><label class="mix-field"><span>Level <b>${fmt(level(m, c.id))} dB</b></span><input type="range" min="-60" max="6" step="0.1" value="${level(m, c.id)}" data-action="mix-level" data-id="${esc(c.id)}" aria-label="Channel level"></label>${c.role !== 'master' ? `<label class="mix-field"><span>Pan <b>${panLabel(pan(m, c.id))}</b></span><input type="range" min="-100" max="100" value="${pan(m, c.id)}" data-action="mix-pan" data-id="${esc(c.id)}" aria-label="Channel pan"></label>` : ''}<button class="btn ghost mix-full" data-action="mix-reset-channel" data-id="${esc(c.id)}">Reset level & pan</button></section><section class="mix-inspector-section"><div class="eyebrow">ASSISTANT LOCKS</div><p class="mix-empty-note">Keep the decisions you want to preserve.</p><div class="mix-lock-list">${['Gain', 'EQ', 'Compression', 'Pan'].map(x => `<button class="${locks[x.toLowerCase()] ? 'is-locked' : ''}" data-action="mix-toggle-lock" data-id="${esc(c.id)}" data-lock="${x.toLowerCase()}" aria-pressed="${!!locks[x.toLowerCase()]}">${icon('lock', 14)}<span>${x}</span><b>${locks[x.toLowerCase()] ? 'Locked' : 'Open'}</b></button>`).join('')}</div></section>`;
  }
  function effectsInspector(c, m) {
    return `<section class="mix-inspector-section"><div class="row spread"><div class="eyebrow">INSERT CHAIN</div><span class="mix-count">${fxList(m, c).length}</span></div><div class="mix-inspector-fx">${fxList(m, c).map((name, i) => `<button data-action="mix-open-effects" data-id="${esc(c.id)}" data-effect="${i}"><span class="mono">${String(i + 1).padStart(2, '0')}</span><strong>${esc(name)}</strong>${icon('chevron-right', 14)}</button>`).join('')}</div><button class="btn ghost mix-full" data-action="open-library" data-kind="effects" data-target="${esc(c.id)}">${icon('plus', 14)} Add effect</button></section><section class="mix-inspector-section"><div class="eyebrow">EFFECT RACK</div><button class="btn primary mix-full" data-action="mix-open-effects" data-id="${esc(c.id)}">Open sound rack ${icon('arrow-right', 14)}</button></section>`;
  }
  function inspector(state) {
    const m = model(state), c = chosen(state);
    return `<aside class="mix-inspector panel"><div class="mix-inspector-header"><div><span class="eyebrow">SELECTED ${c.role.toUpperCase()}</span><h3>${esc(c.name)}</h3><p>${esc(c.source)}</p></div><span class="mix-inspector-symbol">${icon(c.role === 'master' ? 'headphones' : 'sliders', 21)}</span></div><div class="mix-inspector-tabs" role="tablist">${['channel', 'effects', 'routing'].map(tab => `<button role="tab" aria-selected="${m.inspector === tab}" class="${m.inspector === tab ? 'is-on' : ''}" data-action="mix-inspector-tab" data-tab="${tab}">${tab[0].toUpperCase() + tab.slice(1)}</button>`).join('')}</div><div class="mix-inspector-body">${m.inspector === 'effects' ? effectsInspector(c, m) : m.inspector === 'channel' ? channelInspector(c, m) : routingInspector(c, m)}</div></aside>`;
  }
  function proposals(state) {
    const m = model(state);
    let items = [
      { id: 'guitar-level', channel: 'guitar', category: 'gain', name: 'Guitar air', change: 'Level −1.5 dB', why: 'Give the lead melody a little more room.', amount: -1.5 },
      { id: 'piano-eq', channel: 'piano', category: 'eq', name: 'Sky piano', change: 'EQ −2 dB · 350 Hz', why: 'Reduce low-mid overlap with the guitar.', effect: 'EQ · Assistant' },
      { id: 'master-level', channel: 'master', category: 'gain', name: 'Master', change: 'Output trim −1 dB', why: 'Leave space below the chosen peak target.', amount: -1 }
    ];
    if (m.assistantTab === 'master') items = [
      { id: 'master-level', channel: 'master', category: 'gain', name: 'Master', change: 'Output trim −1 dB', why: 'Keep a little peak margin at the output.', amount: -1 },
      { id: 'master-eq', channel: 'master', category: 'eq', name: 'Master', change: 'Gentle corrective EQ', why: 'A small low-mid cut to balance the full mix.', effect: 'EQ · Master assistant' }
    ];
    else if (m.scope !== 'all') items = items.filter(x => x.channel === state.selected);
    return items.map(x => ({ ...x, locked: !!(m.locks[x.channel] || {})[x.category] }));
  }
  function assistant(state) {
    const m = model(state), items = proposals(state), selectedCount = items.filter(x => !x.locked && m.checked.includes(x.id)).length;
    const titles = { recommendations: 'Mix assistant', auto: 'Auto mix', master: 'Master assistant' };
    const ready = m.assistantAnalyzed;
    return `<div class="mix-assistant-shade" data-action="mix-close-assistant"></div><aside class="mix-assistant-drawer" aria-label="${titles[m.assistantTab] || titles.recommendations}"><header><div><h2>${titles[m.assistantTab] || titles.recommendations}</h2></div><button class="icon-btn" data-action="mix-close-assistant" aria-label="Close assistant">${icon('x', 20)}</button></header><div class="mix-assistant-nav">${['recommendations', 'auto', 'master'].map((tab, i) => `<button class="${m.assistantTab === tab ? 'is-on' : ''}" data-action="mix-assistant-tab" data-tab="${tab}">${['Corrections', 'Auto mix', 'Master'][i]}</button>`).join('')}</div><div class="mix-assistant-body">
      <div class="mix-analysis-range"><div class="row spread"><span class="eyebrow">ANALYSIS RANGE</span><button data-action="mix-use-loop">Use loop</button></div><select data-action="mix-assistant-range" aria-label="Analysis range"><option value="verse" ${m.range === 'verse' ? 'selected' : ''}>Verse · bars 9–17</option><option value="chorus" ${m.range === 'chorus' ? 'selected' : ''}>Chorus · bars 17–25</option><option value="loop" ${m.range === 'loop' ? 'selected' : ''}>Current loop · bars 9–17</option></select><div class="mix-analysis-options"><label>Scope<select data-action="mix-assistant-scope" ${m.assistantTab !== 'recommendations' ? 'disabled' : ''}><option value="all" ${m.scope === 'all' || m.assistantTab !== 'recommendations' ? 'selected' : ''}>All audible channels</option>${m.assistantTab === 'recommendations' ? `<option value="track" ${m.scope === 'track' ? 'selected' : ''}>Selected track only</option>` : ''}</select></label><label>${m.assistantTab === 'master' ? 'Target' : 'Peak target'}${m.assistantTab === 'master' ? `<select data-action="mix-master-target"><option>Balanced · −14 LUFS</option><option>Dynamic · −18 LUFS</option><option>Loud · −11 LUFS</option><option>Aggressive · −8 LUFS</option></select>` : `<select data-action="mix-peak-target"><option value="-6" ${m.peak === '-6' ? 'selected' : ''}>−6 dBFS</option><option value="-3" ${m.peak === '-3' ? 'selected' : ''}>−3 dBFS</option><option value="-1" ${m.peak === '-1' ? 'selected' : ''}>−1 dBFS</option></select>`}</label></div><p>${icon('info', 13)}This range guides changes for the whole song.</p></div>
      ${m.assistantApplied ? `<div class="mix-applied-card">${icon('check', 25)}<h3>Changes applied</h3><p>The source clips and notes stay in place.</p><button class="btn" data-action="mix-undo">Undo mix changes</button></div>` : !ready ? `<div class="mix-assistant-empty"><h3>Mix analysis</h3><p>Analyze the selected range to review changes.</p><button class="btn primary" data-action="mix-analyze">${icon('sparkles', 16)}${m.assistantTab === 'auto' ? 'Generate three mixes' : 'Analyze this range'}</button></div>` : m.assistantTab === 'auto' ? `<div class="mix-candidate-list">${[['natural', 'Natural', 'Gain + subtractive EQ', '−18.6 LUFS', '−6.4 dBFS'], ['punchy', 'Punchy', 'Gain + EQ + compression', '−18.0 LUFS', '−6.1 dBFS'], ['wide', 'Wide', 'Gain + EQ + pan', '−18.5 LUFS', '−6.3 dBFS']].map(([id, title, desc, loudness, peak]) => `<button class="mix-candidate ${m.candidate === id ? 'is-selected' : ''}" data-action="mix-candidate" data-id="${id}"><span class="row spread"><strong>${title}</strong><i>${m.candidate === id ? icon('check', 15) : ''}</i></span><small>${desc}</small><span class="mix-candidate-metrics"><b>${loudness}</b><span>Peak ${peak}</span></span></button>`).join('')}</div>` : `<section class="mix-suggestion-section"><div class="row spread"><span class="eyebrow">RECOMMENDED CHANGES</span><span class="mix-count">${items.length}</span></div>${items.length ? items.map(x => `<label class="mix-suggestion ${x.locked ? 'is-locked' : ''}"><input type="checkbox" data-action="mix-check-suggestion" data-id="${x.id}" ${m.checked.includes(x.id) && !x.locked ? 'checked' : ''} ${x.locked ? 'disabled' : ''}><span><small>${esc(x.name)} ${x.locked ? '· Locked' : ''}</small><strong>${x.change}</strong><em>${x.why}</em></span>${x.locked ? icon('lock', 14) : ''}</label>`).join('') : `<p class="mix-empty-note">Choose All audible channels to review this example mix.</p>`}</section>`}
      ${ready && !m.assistantApplied ? `<div class="mix-ab-card"><span class="eyebrow">COMPARE BEFORE APPLYING</span><div><button class="${m.ab === 'original' ? 'is-on' : ''}" data-action="mix-ab" data-mode="original"><b>A</b> Original</button><button class="${m.ab === 'suggested' ? 'is-on' : ''}" data-action="mix-ab" data-mode="suggested"><b>B</b> ${m.assistantTab === 'auto' ? 'Selected mix' : 'Suggested'}</button></div><small>${m.ab === 'original' ? 'Original mix selected' : 'Suggested mix selected'} · temporary preview</small></div>` : ''}
    </div><footer>${m.assistantApplied ? `<button class="btn primary mix-full" data-action="mix-close-assistant">Back to the console</button>` : ready ? `<span>One Undo for the whole change.</span><button class="btn primary" data-action="mix-apply" ${m.assistantTab !== 'auto' && selectedCount === 0 ? 'disabled' : ''}>${m.assistantTab === 'auto' ? 'Apply selected mix' : `Apply ${selectedCount} changes`}</button>` : `<span>No changes applied.</span><button class="btn ghost" data-action="mix-close-assistant">Close</button>`}</footer></aside>`;
  }
  window.SkyViews.mix = function (state) {
    const m = model(state), all = channels(), normal = all.filter(c => c.id !== 'master'), master = all.find(c => c.id === 'master');
    const soloCount = Object.values(m.solo).filter(Boolean).length;
    return `<div class="mix-view"><div class="mix-page-head"><div><div class="row"><h2>Mixing</h2><span class="tag">${all.length} channels</span>${soloCount ? `<button class="mix-solo-status" data-action="mix-clear-solo">${soloCount} solo · Clear</button>` : ''}</div></div><div class="row"><div class="mix-add-control"><button class="btn" data-action="mix-add-menu">${icon('plus', 15)} Bus / return ${icon('chevron-down', 13)}</button>${m.addMenu ? `<div class="mix-add-popover"><button data-action="mix-add-bus">${icon('layers', 16)}Group bus<small>Route tracks to one bus</small></button><button data-action="mix-add-return">${icon('wave', 16)}Reverb return<small>Create a 100% wet return</small></button></div>` : ''}</div><button class="btn primary" data-action="mix-open-assistant">${icon('sparkles', 16)} Mix assistant</button></div></div><div class="mix-layout"><section class="mix-console panel"><div class="mix-console-caption"><span>CHANNEL STRIPS</span><span>Tracks <i></i> Buses <i></i> Returns</span></div><div class="mix-console-wrap"><div class="mix-channel-scroll">${normal.map((c, i) => strip(c, state, i)).join('')}</div><div class="mix-pinned-master">${strip(master, state, normal.length)}</div></div></section>${inspector(state)}</div>${state.mixAssistant ? assistant(state) : ''}</div>`;
  };
  function redraw() { window.Sky.render(); }
  function tell(s) { window.Sky.toast(s); }
  function current() { return model(window.Sky.state); }
  function choose(id) {
    const c = channels().find(x => x.id === id); if (!c) return;
    const m = current();
    if (c.role === 'track') { window.Sky.selectTrack(id); m.auxSelected = null; }
    else { m.auxSelected = id; m.trackAtAuxSelect = window.Sky.state.selected; }
  }
  function invalidate(m) { m.assistantAnalyzed = false; m.assistantApplied = false; m.ab = 'original'; }
  const A = window.SkyActions;
  A['mix-select-channel'] = el => { choose(el.dataset.id); redraw(); };
  A['mix-select-aux'] = A['mix-select-channel'];
  A['mix-inspector-tab'] = el => { current().inspector = el.dataset.tab; redraw(); };
  A['mix-show-routing'] = el => { choose(el.dataset.id); current().inspector = 'routing'; redraw(); };
  A['mix-level'] = (el, event) => {
    if (event && event.type === 'click') return;
    const m = current(), id = el.dataset.id, value = Math.max(-60, Math.min(6, Number(el.value) || 0));
    m.levels[id] = value; invalidate(m);
    document.querySelectorAll(`[data-level-for="${id}"]`).forEach(n => n.value = value);
    document.querySelectorAll(`.mix-fader[data-id="${id}"]`).forEach(n => n.value = value);
    const meterNode = document.querySelector(`.mix-strip[data-channel="${id}"] .mix-meter`);
    if (meterNode) Array.from(meterNode.children).forEach((n, i) => n.style.height = `${Math.max(0, Math.min(92, 68 + value * 1.4) - i * 6)}%`);
    if (!event || event.type === 'change') redraw();
  };
  A['mix-pan'] = (el, event) => { if (event && event.type === 'click') return; const m = current(), id = el.dataset.id; m.pans[id] = Number(el.value); invalidate(m); document.querySelectorAll(`[data-pan-for="${id}"]`).forEach(n => n.textContent = panLabel(el.value)); if (!event || event.type === 'change') redraw(); };
  for (const kind of ['mute', 'solo']) A['mix-toggle-' + kind] = el => { const m = current(), key = kind === 'mute' ? 'muted' : 'solo'; m[key][el.dataset.id] = !m[key][el.dataset.id]; invalidate(m); redraw(); };
  A['mix-clear-solo'] = () => { current().solo = {}; redraw(); };
  A['mix-reset-channel'] = el => { const m = current(); m.levels[el.dataset.id] = 0; m.pans[el.dataset.id] = 0; invalidate(m); redraw(); tell('Channel level and pan reset.'); };
  A['mix-open-effects'] = el => { window.Sky.openSound(el.dataset.id, Number(el.dataset.effect || 0)); redraw(); };
  A['mix-route'] = el => {
    const m = current(), id = el.dataset.id, dest = el.value;
    if (createsLoop(m, id, dest)) { tell('That route would create a feedback loop. Choose another output.'); redraw(); return; }
    m.routes[id] = dest; const track = window.Sky.tracks.find(t => t.id === id); if (track) track.out = dest === 'none' ? 'No output' : (channels().find(c => c.id === dest) || {}).name || 'Master'; invalidate(m); redraw(); tell('Output routed to ' + routeName(m, channels().find(x => x.id === id)) + '.');
  };
  A['mix-send-level'] = (el, event) => { if (event && event.type === 'click') return; const m = current(), c = channels().find(x => x.id === el.dataset.id), send = editableSends(m, c).find(s => s.id === el.dataset.send); if (send) send.level = Number(el.value); const out = el.parentElement.querySelector('output'); if (out) out.textContent = fmt(el.value) + ' dB'; invalidate(m); if (!event || event.type === 'change') redraw(); };
  A['mix-send-tap'] = el => { const m = current(), c = channels().find(x => x.id === el.dataset.id), s = editableSends(m, c).find(x => x.id === el.dataset.send); if (s) s.tap = el.dataset.tap; invalidate(m); redraw(); };
  A['mix-remove-send'] = el => { const m = current(), c = channels().find(x => x.id === el.dataset.id); m.sends[c.id] = editableSends(m, c).filter(s => s.id !== el.dataset.send); invalidate(m); redraw(); };
  A['mix-add-send'] = el => { if (!el.value) return; const m = current(), c = channels().find(x => x.id === el.dataset.id); if (createsLoop(m, c.id, el.value)) { tell('That send would create a feedback loop. Choose another bus.'); redraw(); return; } editableSends(m, c).push({ id: el.value, level: -12, tap: 'post' }); invalidate(m); redraw(); tell('Send added at −12 dB.'); };
  A['mix-toggle-lock'] = el => { const m = current(), id = el.dataset.id, key = el.dataset.lock; m.locks[id] = m.locks[id] || {}; m.locks[id][key] = !m.locks[id][key]; invalidate(m); redraw(); };
  A['mix-add-menu'] = () => { current().addMenu = !current().addMenu; redraw(); };
  for (const role of ['bus', 'return']) A['mix-add-' + role] = () => { const m = current(), n = m.added.length + 1, c = { id: role + '-' + n, name: role === 'bus' ? 'Bus ' + n : 'Reverb ' + n, type: role.toUpperCase(), role, source: role === 'bus' ? 'Group bus' : 'Shared space', out: 'Master', fx: role === 'bus' ? [] : ['Reverb · 100% wet'] }; m.added.push(c); m.addMenu = false; choose(c.id); m.inspector = 'routing'; redraw(); tell(c.name + ' added.'); };
  A['mix-open-assistant'] = () => { const m = current(); window.Sky.state.mixAssistant = true; m.assistantTab = 'recommendations'; redraw(); };
  A['mix-master-assistant'] = () => { const m = current(); window.Sky.state.mixAssistant = true; m.assistantTab = 'master'; invalidate(m); m.checked = ['master-level', 'master-eq']; redraw(); };
  A['mix-close-assistant'] = () => { window.Sky.state.mixAssistant = false; current().ab = 'original'; redraw(); };
  A['mix-assistant-tab'] = el => { const m = current(); m.assistantTab = el.dataset.tab; invalidate(m); m.checked = m.assistantTab === 'master' ? ['master-level', 'master-eq'] : ['guitar-level', 'piano-eq', 'master-level']; redraw(); };
  A['mix-assistant-range'] = el => { const m = current(); m.range = el.value; invalidate(m); redraw(); };
  A['mix-use-loop'] = () => { const m = current(); m.range = 'loop'; invalidate(m); redraw(); };
  A['mix-assistant-scope'] = el => { const m = current(); m.scope = el.value; invalidate(m); redraw(); };
  A['mix-peak-target'] = el => { const m = current(); m.peak = el.value; invalidate(m); redraw(); };
  A['mix-master-target'] = el => { const m = current(); m.masterTarget = el.value; invalidate(m); redraw(); };
  A['mix-analyze'] = () => { const m = current(); m.assistantAnalyzed = true; m.assistantApplied = false; m.ab = 'original'; redraw(); tell('Example review ready. Audio analysis is simulated in this prototype.'); };
  A['mix-check-suggestion'] = (el, event) => { if (event && event.type === 'click') return; const m = current(); m.checked = el.checked ? [...new Set(m.checked.concat(el.dataset.id))] : m.checked.filter(id => id !== el.dataset.id); redraw(); };
  A['mix-ab'] = el => { current().ab = el.dataset.mode; redraw(); };
  A['mix-candidate'] = el => { current().candidate = el.dataset.id; redraw(); };
  A['mix-apply'] = () => {
    const state = window.Sky.state, m = current();
    m.undo = { levels: { ...m.levels }, pans: { ...m.pans }, fx: JSON.parse(JSON.stringify(m.fx)) };
    if (m.assistantTab === 'auto') { if (!(m.locks.guitar || {}).gain) m.levels.guitar = level(m, 'guitar') - 1.5; if (!(m.locks.master || {}).gain) m.levels.master = level(m, 'master') - 1; if (m.candidate === 'wide' && !(m.locks.guitar || {}).pan) m.pans.guitar = 32; if (m.candidate === 'punchy' && !(m.locks.guitar || {}).compression) m.fx.guitar = fxList(m, channels().find(c => c.id === 'guitar')).concat('Compressor · Auto mix'); }
    else proposals(state).filter(x => !x.locked && m.checked.includes(x.id)).forEach(x => { if (x.amount) m.levels[x.channel] = level(m, x.channel) + x.amount; if (x.effect) m.fx[x.channel] = fxList(m, channels().find(c => c.id === x.channel)).concat(x.effect); });
    m.assistantApplied = true; m.assistantAnalyzed = false; m.ab = 'original'; redraw(); tell('Mix changes applied as one step. Undo is available.');
  };
  A['mix-undo'] = () => { const m = current(); if (!m.undo) { tell('No mix changes to undo.'); return; } Object.assign(m, m.undo); m.undo = null; m.assistantApplied = false; m.assistantAnalyzed = false; redraw(); tell('Mix changes undone together.'); };
})();
