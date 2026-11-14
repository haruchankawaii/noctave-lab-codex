/* Noctave Lab / Sky v2 — Ideas workspace. UI prototype only, no audio processing. */
(function () {
  'use strict';
  const esc = value => String(value == null ? '' : value).replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
  const ico = (name, size = 18) => window.Sky.icon(name, size);
  const uid = prefix => prefix + '-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 6);
  const noteNames = ['D5', 'C♯5', 'B4', 'A4', 'G4', 'F♯4', 'E4', 'D4'];
  const noteData = [[.12,7,.72],[.9,5,.54],[1.5,3,.7],[2.3,2,.8],[3.15,3,.64],[3.95,5,.65],[4.7,6,.55],[5.4,4,.8],[6.3,3,.7],[7.12,1,.7],[8,2,.85],[8.95,3,.8],[9.85,5,.65],[10.6,4,.7],[11.4,3,.7],[12.2,5,.7],[13,6,.8],[14,7,1.5]];
  function init(state) {
    if (!state.ideas) state.ideas = {
      step: 'capture', selectedTake: 0, analyzed: false, analysisTakeId: null, analyzing: false,
      role: 'Humming / vocal melody', key: 'D major', timing: '1/16', strength: 65,
      normalize: true, voice: 'Soft keys', audition: 'raw', previewing: false, recording: false,
      clipName: 'Morning melody', destination: 'new', appliedClips: [], lastApply: null,
      selectedNote: -1, notice: '',
      takes: [
        {id:'melody-original', name:'First melody', role:'Humming / vocal melody', input:'Input 1 · mono', length:'00:18', seed:2},
        {id:'guitar-original', name:'Guitar texture', role:'Melody / instrument', input:'Input 2 · mono', length:'00:16', seed:5},
        {id:'bass-original', name:'Low motif', role:'Bass reference', input:'Imported audio', length:'00:12', seed:9}
      ]
    };
    const i = state.ideas;
    i.selectedTake = Math.min(Math.max(0, i.selectedTake), i.takes.length - 1);
    return i;
  }
  function current(i) { return i.takes[i.selectedTake]; }
  function ready(i) { return i.analyzed && i.analysisTakeId === current(i).id; }
  function wave(seed, compact) {
    const width = 760, height = compact ? 34 : 64, mid = height / 2;
    let path = '';
    for (let x = 1, n = 0; x < width; x += 4, n++) {
      const envelope = .2 + .8 * Math.abs(Math.sin(n * .043 + seed));
      const h = (2 + Math.abs(Math.sin(n * 1.13 + seed) * Math.cos(n * .23)) * (height - 6)) * envelope;
      path += 'M' + x + ',' + (mid - h / 2).toFixed(1) + 'v' + h.toFixed(1);
    }
    return '<svg class="ideas-wave-svg" viewBox="0 0 '+width+' '+height+'" preserveAspectRatio="none" aria-hidden="true"><path d="'+path+'"/></svg>';
  }
  function selectField(label, name, options, value, extra) {
    return '<label class="ideas-field"><span>'+esc(label)+'</span><select data-action="ideas-control" data-field="'+name+'" '+(extra || '')+'>'+options.map(o => '<option'+(value === o ? ' selected' : '')+'>'+esc(o)+'</option>').join('')+'</select></label>';
  }
  function stepper(i) {
    const steps = [['capture','Capture','Keep the raw takes'],['interpret','Interpret','Review editable notes'],['apply','Apply','Add a MIDI copy']];
    return '<nav class="ideas-stepper" aria-label="Idea to arrangement">'+steps.map(([id,label,sub], n) => {
      const complete = n === 0 ? ready(i) : n === 1 ? i.appliedClips.length > 0 : false;
      return '<button class="ideas-step '+(i.step === id ? 'active' : '')+' '+(complete ? 'complete' : '')+'" data-action="ideas-step" data-step="'+id+'" '+(id === 'apply' && !ready(i) ? 'disabled title="Analyze a take and review its notes first"' : '')+' '+(i.step === id ? 'aria-current="step"' : '')+'><span class="ideas-step-number">'+(complete ? ico('check',16) : '0'+(n+1))+'</span><span><strong>'+label+'</strong><small>'+sub+'</small></span>'+ico('arrow-right',16)+'</button>';
    }).join('')+'</nav>';
  }
  function takes(i) {
    return '<section class="ideas-takes panel"><div class="ideas-panel-heading"><div><h2>Original takes <span class="ideas-count">'+i.takes.length+'</span></h2><p>Choose a source. Your audio stays intact.</p></div><button class="btn ghost" data-action="ideas-import">'+ico('folder',16)+' Import</button></div><div class="ideas-take-table"><div class="ideas-take-labels"><span>TAKE / ROLE</span><span>RECORDING</span><span>LENGTH</span></div>'+i.takes.map((t, n) => '<article class="ideas-take '+(n === i.selectedTake ? 'selected' : '')+'"><button class="ideas-take-identity" data-action="ideas-select" data-take="'+n+'" aria-pressed="'+(n===i.selectedTake)+'"><span class="ideas-source-icon">'+ico(n===0?'mic':n===1?'guitar':'wave',20)+'</span><span><strong>'+esc(t.name)+'</strong><small>'+esc(t.role)+'</small></span></button><button class="ideas-take-wave" data-action="ideas-select" data-take="'+n+'" aria-label="Select '+esc(t.name)+'">'+wave(t.seed,true)+'</button><span class="ideas-take-length mono">'+esc(t.length)+'</span><button class="icon-btn" data-action="ideas-take-preview" data-take="'+n+'" aria-label="'+(i.previewing && n === i.selectedTake ? 'Stop preview' : 'Preview '+esc(t.name))+'" title="Preview '+esc(t.name)+'">'+ico(i.previewing && n===i.selectedTake?'stop':'play',16)+'</button></article>').join('')+'</div><div class="ideas-source-footer">'+ico('shield',15)+' Original audio is retained when you analyze or apply MIDI.</div></section>';
  }
  function captureInspector(i) {
    const take = current(i);
    return '<aside class="ideas-inspector panel"><div class="ideas-inspector-heading"><span class="eyebrow">SELECTED TAKE</span><h2>'+esc(take.name)+'</h2><span class="ideas-source-pill">'+ico('lock',13)+' Original audio</span></div>'+selectField('Interpret as','role',['Humming / vocal melody','Melody / instrument','Bass reference'],i.role)+'<div class="ideas-readout"><span>Source</span><strong>'+esc(take.input)+'</strong></div><div class="ideas-readout"><span>Length</span><strong class="mono">'+esc(take.length)+'</strong></div><div class="ideas-divider"></div><div class="ideas-inspector-copy"><h3>Analyze the selected source</h3><p>Analyze this take, then compare the original with an editable MIDI preview.</p></div><button class="btn primary ideas-full" data-action="ideas-analyze" '+(i.analyzing?'disabled':'')+'>'+(i.analyzing?'<span class="ideas-spinner"></span> Analyzing take…':ico('sliders',16)+' Analyze selected take')+'</button></aside>';
  }
  function capture(i) {
    return '<div class="ideas-content-grid"><div class="ideas-capture-main">'+takes(i)+'<section class="ideas-record-panel panel '+(i.recording?'recording':'')+'"><div class="ideas-record-heading"><span class="ideas-record-dot"></span><div><h2>'+(i.recording?'Recording take…':'Record a layer')+'</h2></div></div><div class="ideas-record-controls"><label class="ideas-inline-field"><span>Input</span><select data-action="ideas-control" data-field="recordInput"><option>Input 1 · mono</option><option>Input 2 · mono</option></select></label><label class="ideas-monitor"><input type="checkbox" data-action="ideas-control" data-field="monitor" '+(i.monitor?'checked':'')+'>'+ico('headphones',16)+' Monitor</label><button class="btn '+(i.recording?'primary':'')+'" data-action="ideas-record">'+ico(i.recording?'stop':'record',16)+(i.recording?' Keep take':' Record take')+'</button></div></section></div>'+captureInspector(i)+'</div>';
  }
  function piano(i) {
    const exact = i.timing === 'Exact';
    const snap = i.timing === '1/8' ? 1 : i.timing === '1/4' ? 2 : .5;
    return '<div class="ideas-piano"><div class="ideas-piano-ruler"><span></span><div>'+[1,2,3,4,5,6,7,8].map(n=>'<b>'+n+'</b>').join('')+'</div><div class="ideas-piano-body"><div class="ideas-pitch-labels">'+noteNames.map((n,index)=>'<span class="'+(index%2?'tinted':'')+'">'+(i.role==='Bass reference'?n.replace('5','3').replace('4','2'):n)+'</span>').join('')+'</div><div class="ideas-note-grid">'+noteData.map(([beat,pitch,duration],n)=>{
      const snapped = exact ? beat : beat + (Math.round(beat/snap)*snap-beat)*(i.strength/100);
      return '<button class="ideas-midi-note '+(n===i.selectedNote?'selected':'')+' '+([4,12].includes(n)?'review':'')+'" style="left:'+((snapped/16)*100)+'%;top:'+(pitch*12.5+3)+'%;width:'+Math.max(2,duration/16*100)+'%" data-action="ideas-note" data-note="'+n+'" aria-label="'+esc(noteNames[pitch])+' note '+(n+1)+'" title="'+esc(noteNames[pitch])+' · note '+(n+1)+'"></button>';
    }).join('')+'</div></div><div class="ideas-piano-velocity"><span>VEL</span><div>'+noteData.map((n,index)=>'<i style="left:'+((n[0]/16)*100)+'%;height:'+(i.normalize?14:6+(index%4)*4)+'px"></i>').join('')+'</div></div></div>';
  }
  function review(i) {
    const take = current(i), isReady = ready(i);
    return '<section class="ideas-review panel"><div class="ideas-panel-heading"><div><h2>Audio &amp; MIDI review</h2><p>'+esc(take.name)+' · '+esc(take.length)+' · source kept separately</p></div><button class="btn ghost" data-action="ideas-analyze" '+(i.analyzing?'disabled':'')+'>'+ico('sliders',15)+(i.analyzing?' Analyzing…':' Re-analyze')+'</button></div><div class="ideas-review-source '+(i.audition==='raw'?'audition-active':'')+'"><div class="ideas-lane-heading"><button class="ideas-ab-button '+(i.audition==='raw'?'active':'')+'" data-action="ideas-audition" data-target="raw"><b>A</b> Original audio</button><span class="ideas-lock-label">'+ico('lock',12)+' Preserved source</span></div><div class="ideas-review-wave">'+wave(take.seed,false)+'</div></div><div class="ideas-review-midi '+(i.audition==='midi'?'audition-active':'')+'"><div class="ideas-lane-heading"><button class="ideas-ab-button '+(i.audition==='midi'?'active':'')+'" data-action="ideas-audition" data-target="midi"><b>B</b> Interpreted MIDI</button><span class="ideas-midi-meta mono">'+(isReady?'18 notes · 8 bars':'Analysis needed')+'</span></div>'+(isReady?piano(i):'<div class="ideas-analysis-empty"><span>'+ico('wave',34)+'</span><h3>Interpret this original take</h3><p>The MIDI preview will appear here for comparison.</p><button class="btn primary" data-action="ideas-analyze" '+(i.analyzing?'disabled':'')+'>'+(i.analyzing?'Analyzing…':'Analyze take')+'</button></div>')+'</div><div class="ideas-review-footer"><button class="btn" data-action="ideas-preview" '+(!isReady&&i.audition==='midi'?'disabled':'')+'>'+ico(i.previewing?'stop':'play',16)+(i.previewing?' Stop preview':' Preview '+(i.audition==='raw'?'original':'MIDI'))+'</button><span class="ideas-review-note">'+(i.selectedNote>=0?'Note '+(i.selectedNote+1)+' selected · '+esc(noteNames[noteData[i.selectedNote][1]]):'<i></i> 2 outlined notes to check by ear')+'</span></div></section>';
  }
  function interpretInspector(i) {
    return '<aside class="ideas-inspector panel"><div class="ideas-inspector-heading"><span class="eyebrow">INTERPRETATION</span><h2>Shape the notes</h2></div>'+selectField('Role','role',['Humming / vocal melody','Melody / instrument','Bass reference'],i.role)+'<div class="ideas-paired-fields">'+selectField('Scale','key',['D major','G major','A major','B minor'],i.key)+selectField('Timing','timing',['Exact','1/16','1/8','1/4'],i.timing)+'</div><label class="ideas-field ideas-strength"><span>Strength <b>'+i.strength+'%</b></span><input type="range" min="0" max="100" value="'+i.strength+'" data-action="ideas-control" data-field="strength"><small><span>Keep the feel</span><span>Tighter grid</span></small></label><label class="ideas-check"><input type="checkbox" data-action="ideas-control" data-field="normalize" '+(i.normalize?'checked':'')+'>Normalize velocity</label>'+selectField('Preview instrument','voice',['Soft keys','Warm keys','Bass pluck'],i.voice)+'<div class="ideas-divider"></div><p class="ideas-inspector-footnote">These adjustments affect the MIDI preview. The original recording remains available as A.</p><button class="btn primary ideas-full" data-action="ideas-step" data-step="apply" '+(!ready(i)?'disabled':'')+'>Review destination '+ico('arrow-right',16)+'</button></aside>';
  }
  function interpret(i) { return '<div class="ideas-content-grid">'+review(i)+interpretInspector(i)+'</div>'; }
  function appliedList(i) {
    if (!i.appliedClips.length) return '';
    return '<section class="ideas-applied-list"><h3>Applied from this stack</h3>'+i.appliedClips.map(c=>'<div><span class="ideas-applied-icon">'+ico('keyboard',16)+'</span><span><strong>'+esc(c.name)+'</strong><small>'+esc(c.trackName)+' · editable MIDI copy</small></span><span class="tag">Added</span></div>').join('')+'</section>';
  }
  function apply(i) {
    const take = current(i), success = i.lastApply;
    const tracks = (Array.isArray(window.Sky.tracks)?window.Sky.tracks:[]).filter(t=>t.type==='MIDI');
    return '<div class="ideas-content-grid"><section class="ideas-apply-panel panel"><div class="ideas-panel-heading"><div><h2>'+(success?'MIDI added to arrangement':'Apply MIDI copy')+'</h2><p>Original audio remains in this stack.</p></div><span class="ideas-apply-symbol">'+ico(success?'check':'keyboard',24)+'</span></div><div class="ideas-copy-flow"><div><span class="eyebrow">FROM</span><span class="ideas-copy-icon">'+ico('wave',24)+'</span><strong>'+esc(take.name)+'</strong><small>Original audio · '+esc(take.length)+'</small><span class="ideas-source-pill">'+ico('lock',12)+' Preserved</span></div><span class="ideas-copy-arrow">'+ico('arrow-right',24)+'</span><div class="destination"><span class="eyebrow">TO</span><span class="ideas-copy-icon">'+ico('keyboard',24)+'</span><strong>'+esc(i.clipName||'Morning melody')+'</strong><small>18 notes · 8 bars · '+esc(i.key)+'</small><span class="ideas-source-pill">'+ico('pencil',12)+' Editable MIDI</span></div></div><div class="ideas-apply-detail"><span>'+ico('check',15)+' Raw takes stay in this stack</span><span>'+ico('check',15)+' Existing clips are preserved</span><span>'+ico('undo',15)+' Undo the last apply</span></div>'+(success?'<div class="ideas-success"><span>'+ico('check',18)+' '+esc(success.name)+' was added to '+esc(success.trackName)+'.</span><div><button class="btn ghost" data-action="ideas-undo">'+ico('undo',15)+' Undo</button><button class="btn primary" data-action="ideas-open-arrange">Open in Arrange '+ico('arrow-right',15)+'</button></div></div>':'')+appliedList(i)+'</section><aside class="ideas-inspector panel"><div class="ideas-inspector-heading"><span class="eyebrow">DESTINATION</span><h2>Add to arrangement</h2></div><label class="ideas-field"><span>Clip name</span><input type="text" value="'+esc(i.clipName)+'" data-action="ideas-control" data-field="clipName" maxlength="48"></label><label class="ideas-field"><span>Track</span><select data-action="ideas-control" data-field="destination"><option value="new" '+(i.destination==='new'?'selected':'')+'>Create a new MIDI track</option>'+tracks.map(t=>'<option value="'+esc(t.id)+'" '+(i.destination===t.id?'selected':'')+'>'+esc(t.name)+'</option>').join('')+'</select></label><div class="ideas-readout"><span>Instrument</span><strong>Noctave Synth</strong></div><div class="ideas-readout"><span>Position</span><strong class="mono">1.1.1</strong></div><div class="ideas-divider"></div><div class="ideas-inspector-copy"><h3>Original and copy stay independent</h3><p>Editing the MIDI in Arrange will not change this original take.</p></div><button class="btn primary ideas-full" data-action="ideas-apply" '+(!ready(i)?'disabled':'')+'>'+ico('plus',16)+(success?' Apply another copy':' Apply MIDI copy')+'</button><button class="btn ghost ideas-full" data-action="ideas-step" data-step="interpret">'+ico('chevron-left',15)+' Back to interpretation</button></aside></div>';
  }
  window.SkyViews = window.SkyViews || {};
  window.SkyViews.ideas = state => {
    const i = init(state);
    return '<div class="ideas-view"><header class="ideas-workspace-heading"><div><div class="ideas-breadcrumb">Ideas <span>/</span> '+esc(i.name || 'Morning sketch')+'</div><h1>'+esc(i.name || 'Morning sketch')+' <span class="ideas-draft">Draft</span></h1></div><div class="ideas-stack-meta"><span>'+i.takes.length+' raw takes</span><span class="mono">00:18</span><button class="btn" data-action="ideas-add-layer">'+ico('plus',16)+' Add layer</button></div></header>'+stepper(i)+'<div class="ideas-stage-caption"><span>'+ico('shield',14)+' Original takes stay in this stack. Apply creates a separate MIDI copy.</span><span class="ideas-stage-count">STEP '+({capture:'01',interpret:'02',apply:'03'}[i.step])+' / 03</span></div>'+(i.notice?'<div class="ideas-inline-notice" role="status">'+ico('idea',16)+esc(i.notice)+'</div>':'')+(i.step==='capture'?capture(i):i.step==='interpret'?interpret(i):apply(i))+'</div>';
  };
  function ctx() { const state=window.Sky.state;return {state,i:init(state)}; }
  function draw() { window.Sky.render(); }
  function tell(message) { window.Sky.toast(message); }
  function setTake(i,index) {
    i.selectedTake=Math.min(Math.max(0,index),i.takes.length-1);i.role=current(i).role;i.previewing=false;i.selectedNote=-1;i.notice='';
  }
  function analyze() {
    const {i}=ctx();if(i.analyzing)return;i.analyzing=true;i.notice='';i.previewing=false;draw();
    const takeId=current(i).id;
    window.setTimeout(()=>{i.analyzing=false;i.analyzed=true;i.analysisTakeId=takeId;i.step='interpret';i.audition='midi';draw();tell('18 demo notes are ready. Compare A and B before applying.');},650);
  }
  window.SkyActions = window.SkyActions || {};
  Object.assign(window.SkyActions, {
    'ideas-step': el => {const {i}=ctx();const step=el.dataset.step;if(step==='apply'&&!ready(i)){tell('Analyze a take before choosing a destination.');return;}i.step=step;i.previewing=false;draw();},
    'ideas-select': el => {const {i}=ctx();setTake(i,Number(el.dataset.take));draw();},
    'ideas-take-preview': el => {const {i}=ctx();const was=i.previewing&&i.selectedTake===Number(el.dataset.take);setTake(i,Number(el.dataset.take));i.previewing=!was;i.audition='raw';draw();tell(i.previewing?'Original take selected for preview. This prototype does not play audio.':'Preview stopped.');},
    'ideas-control': (el,event) => {if(event&&event.type==='click')return;const {i}=ctx();const key=el.dataset.field;const value=el.type==='checkbox'?el.checked:el.type==='range'?Number(el.value):el.value;i[key]=value;if(key==='role'){current(i).role=value;if(i.analyzed){i.analyzed=false;i.notice='The role changed. Re-analyze this take before applying a MIDI copy.';}}if(event&&event.type==='input'){if(key==='strength'){const label=el.closest('.ideas-strength');const valueLabel=label&&label.querySelector('b');if(valueLabel)valueLabel.textContent=value+'%';}return;}draw();},
    'ideas-analyze': analyze,
    'ideas-audition': el => {const {i}=ctx();i.audition=el.dataset.target;i.previewing=false;draw();},
    'ideas-preview': () => {const {i}=ctx();i.previewing=!i.previewing;draw();tell(i.previewing?(i.audition==='raw'?'Original audio':'MIDI interpretation')+' selected for preview. Audio is illustrative in this prototype.':'Preview stopped.');},
    'ideas-note': el => {const {i}=ctx();i.selectedNote=Number(el.dataset.note);draw();},
    'ideas-add-layer': () => {const {i}=ctx();i.takes.push({id:uid('idea'),name:'New idea '+(i.takes.length+1),role:'Humming / vocal melody',input:'Input 1 · mono',length:'00:18',seed:i.takes.length+3});setTake(i,i.takes.length-1);i.step='capture';draw();tell('A demo layer was added. Choose its role, then analyze it.');},
    'ideas-record': () => {const {i}=ctx();if(!i.recording){i.recording=true;draw();tell('Recording state preview. No microphone is being captured.');return;}i.recording=false;i.takes.push({id:uid('take'),name:'New take '+(i.takes.length+1),role:'Humming / vocal melody',input:i.recordInput||'Input 1 · mono',length:'00:18',seed:i.takes.length+4});setTake(i,i.takes.length-1);draw();tell('Demo take kept. The original layers remain in the stack.');},
    'ideas-import': () => {const input=document.createElement('input');input.type='file';input.accept='audio/*,.wav,.mp3,.flac,.ogg';input.onchange=()=>{const file=input.files&&input.files[0];if(!file)return;const {i}=ctx();i.takes.push({id:uid('import'),name:file.name.replace(/\.[^.]+$/,''),role:'Melody / instrument',input:'Imported audio',length:'00:18',seed:i.takes.length+7});setTake(i,i.takes.length-1);i.step='capture';draw();tell('File name added to the demo stack. No audio is processed or uploaded.');};input.click();},
    'ideas-apply': () => {const {i}=ctx();if(!ready(i)){tell('Analyze and review a take first.');return;}const list=window.Sky.tracks;const name=(i.clipName||'Morning melody').trim()||'Morning melody';const clip={id:uid('idea-midi'),name,sourceTakeId:current(i).id,noteCount:18,key:i.key,bars:8,demo:true};let target=Array.isArray(list)?list.find(t=>t.id===i.destination):null;let addedTrackId=null;if(!target&&Array.isArray(list)){const template=list.find(t=>t.type==='MIDI')||{type:'MIDI',source:'Noctave Synth',out:'Master',fx:[]};target={...JSON.parse(JSON.stringify(template)),id:uid('idea-track'),name,type:'MIDI',source:'Noctave Synth',out:'Master',demo:true,ideaClips:[]};list.push(target);addedTrackId=target.id;}if(target){target.ideaClips=target.ideaClips||[];target.ideaClips.push(clip);}clip.trackName=target?target.name:'New MIDI track';clip.trackId=target?target.id:null;i.appliedClips.push(clip);i.lastApply={...clip,addedTrackId};draw();tell('Editable MIDI copy added. Original takes and existing clips are preserved.');},
    'ideas-undo': () => {const {i}=ctx();const last=i.lastApply;if(!last)return;const list=window.Sky.tracks;if(Array.isArray(list)){if(last.addedTrackId){const index=list.findIndex(t=>t.id===last.addedTrackId);if(index>=0)list.splice(index,1);}else{const target=list.find(t=>t.id===last.trackId);if(target&&target.ideaClips)target.ideaClips=target.ideaClips.filter(c=>c.id!==last.id);}}i.appliedClips=i.appliedClips.filter(c=>c.id!==last.id);i.lastApply=null;draw();tell('Last MIDI apply undone. Raw takes remain unchanged.');},
    'ideas-open-arrange': () => {const {state}=ctx();state.view='arrange';draw();tell('Arrange opened. Your MIDI copy is available as a separate part.');}
  });
})();
