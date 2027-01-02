'use strict';
const $ = (selector) => document.querySelector(selector);
const all = (selector) => [...document.querySelectorAll(selector)];
const doc = document.documentElement;
let theme;
try { theme = localStorage.getItem('sigil-color'); } catch {}
doc.classList.toggle('light', theme === 'light');
$('.theme').onclick = () => {
  const light = doc.classList.toggle('light');
  try { localStorage.setItem('sigil-color', light ? 'light' : 'dark'); } catch {}
  window.dispatchEvent(new Event('colorchange'));
};

function renderField(canvas) {
  const pen = canvas.getContext('2d');
  if (!pen) return;
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const glyph = [[8,27],[27,8],[56,8],[46,18],[31,18],[26,23],[56,36],[36,56],[8,56],[18,46],[32,46],[38,40]];
  let px = 0, py = 0, ax = 0, ay = 0, active = true, last = 0, frame, color;
  function paint(time = 0) {
    if (!active || document.hidden) return;
    if (!still.matches) frame = requestAnimationFrame(paint);
    if (time && time-last < 32) return;
    last = time;
    const t = still.matches ? 0 : time * .00065;
    const w = canvas.width, h = canvas.height, unit = h / 80;
    pen.setTransform(1,0,0,1,0,0);
    pen.clearRect(0, 0, w, h);
    pen.translate(w/2, h/2);
    pen.lineJoin = 'round';
    pen.strokeStyle = pen.fillStyle = color;
    pen.globalAlpha = .23;
    for (let x=-20; x<=20; x++) for (let y=-19; y<=19; y++) {
      if (x*x+y*y>410) continue;
      pen.fillRect(x*unit*2, y*unit*2, unit*.16, unit*.16);
    }
    ax += (px-ax)*.075;
    ay += (py-ay)*.075;
    for (let z=0; z<38; z++) {
      const v = z/37, tilt = -.16 + .23*Math.sin(t*.67+v*.9) + ax*.22;
      const angle = tilt + (v-.5)*(.32 + .17*Math.sin(t*1.75));
      pen.save();
      pen.translate((v-.5)*(13+ax*9)*unit,(.5-v)*(16+ay*8)*unit);
      pen.rotate(angle);
      pen.scale(unit * (.93+.06*Math.cos(t+v)),unit*(.87+.08*Math.sin(t*.8+v)));
      pen.beginPath();
      for (const [x,y] of glyph) pen.lineTo(x-32,y-32);
      pen.closePath();
      pen.globalAlpha = .11+v*v*.7;
      pen.lineWidth = z===37 ? .48 : .17;
      pen.stroke();
      if(z===37){pen.globalAlpha=.18;pen.fill();}
      pen.restore();
    }
  }
  function sync() {
    cancelAnimationFrame(frame);
    const dpr = Math.min(2,devicePixelRatio);
    canvas.width = canvas.clientWidth*dpr;
    canvas.height = canvas.clientHeight*dpr;
    color = getComputedStyle(doc).getPropertyValue('--mint');
    paint();
  }
  canvas.onpointermove = e => {px = e.offsetX/canvas.clientWidth*2-1; py=e.offsetY/canvas.clientHeight*2-1;};
  canvas.onpointerleave = () => {px=py=0;};
  new ResizeObserver(sync).observe(canvas);
  new IntersectionObserver(([entry]) => {active=entry.isIntersecting;sync();}).observe(canvas);
  document.addEventListener('visibilitychange',sync);
  window.addEventListener('colorchange',sync);
  still.addEventListener('change',sync);
}
if ($('#field')) renderField($('#field'));

const captions = {
  editor: ['Ctrl O','Open a file by path. Here SIGIL is editing its own Rust buffer.'],
  cursors: ['Ctrl D','Select a word. Press again to add the next occurrence, then type to edit them together.'],
  snippets: ['Insert snippet', 'The four highlighted fields share a name. Type once to change the variable, its selector and both uses.'],
  palette: ['Ctrl Shift P','Type “history” and press Enter to explore branches of the undo tree.'],
  review: ['Language', 'Review a TypeScript rename across two files. The checkboxes select each change to save.'],
  merge: ['Git', 'The frame time changed on both branches. Compare the base, ours and theirs before choosing which value to keep.'],
  automation: ['Automation', 'The installed Upper extension converts lowercase ASCII letters in the selection to uppercase. The panel shows its access, digest and controls.'],
  search: ['Ctrl Shift F','Search across the workspace, then review the matching source excerpts.']
};
const shots=all('[data-shot]');
for(const [index,tab] of shots.entries()) {
  tab.onclick = () => {
    for(const other of shots) other.setAttribute('aria-pressed',other===tab);
    const key=tab.dataset.shot;
    const [shortcut,caption]=captions[key];
    $('#full-shot').href=$('#shot').src=key+'.webp';
    $('#shot').alt=$('#caption').textContent=caption;
    $('#shortcut').textContent=shortcut;
  };
  tab.onkeydown = event=>{
    const next={ArrowLeft:index-1,ArrowRight:index+1,Home:0,End:shots.length-1}[event.key];
    if (!Number.isInteger(next)) return;
    event.preventDefault();
    const dest=shots[(next+shots.length)%shots.length];
    dest.focus();
    dest.click();
  };
}
function node(tag, text, cls) {
  const item = document.createElement(tag);
  if(text) item.textContent = text;
  if(cls) item.className = cls;
  return item;
}
function setupDownloads() {
  const repo = 'Arhaan-Siddiquee/SIGIL';
  const base='https://github.com/'+repo+'/releases/download/';
  const ua=navigator.userAgentData?.platform || navigator.platform || '';
  const mobile = /android|iphone|ipad/i.test(navigator.userAgent) ||
     (/mac/i.test(ua) && navigator.maxTouchPoints > 1);
  const detected = mobile ? null : /^win/i.test(ua) ? 'windows' : /mac/i.test(ua) ? 'macos' : /linux/i.test(ua) ? 'linux' : null;
  let selected = detected || 'windows';
  const names={windows:'Windows', macos:'macOS', linux:'Linux'};
  let current = window.sigilRelease;
  const processor = $('#architecture');
  const archName = (os,cpu) => os==='macos' ? (cpu==='aarch64' ? 'Apple Silicon' : 'Intel x64')
    : cpu==='aarch64' ? 'ARM64' : 'x64';
  const requestedCPU = /arm64|aarch64/i.test((navigator.platform || '')+' '+navigator.userAgent) ? 'aarch64' : 'x86_64';
  const labels={'-setup.exe':'Installer', '-portable.zip':'Portable ZIP', '.dmg':'Disk image', '.deb':'Debian / Ubuntu', '.rpm':'RPM', '.AppImage':'AppImage'};
  const matcher=/^SIGIL-([0-9a-z.-]+)-(windows|linux|macos)-(x86_64|aarch64)(-setup\.exe|-portable\.zip|\.dmg|\.deb|\.rpm|\.AppImage)$/;
  function packages(release) {
    if (!release || release.draft || !/^v\d+\.\d+\.\d+([.-][a-z0-9.-]+)?$/.test(release.tag_name)) return [];
    if (!Array.isArray(release.assets)) return [];
    return release.assets.flatMap(a=>{
      if(typeof a?.name !== 'string') return [];
      const m=a.name.match(matcher);
      if(!m || m[1]!==release.tag_name.slice(1) || a.browser_download_url!==base+release.tag_name+'/'+a.name ||
          !Number.isSafeInteger(a.size) || !(a.size>0) || !/^sha256:[0-9a-f]{64}$/.test(a.digest))return [];
      return [{...a,version:release.tag_name,os:m[2],cpu:m[3],arch:archName(m[2],m[3]),format:m[4]}];
    }).sort((a,b)=>Object.keys(labels).indexOf(a.format)-Object.keys(labels).indexOf(b.format));
  }
  function availablePackages() {
    const files = packages(current);
    // Only offer the previously tested Apple Silicon build until a current DMG exists.
    if (current?.prerelease && !files.some(f=>f.os==='macos' && f.cpu==='aarch64')) {
      const earlier=packages(window.sigilEarlier).find(f=>f.os==='macos' && f.cpu==='aarch64');
      if (earlier) files.push(earlier);
    }
    return files;
  }
  // No FileReader, file metadata or digest is sent to any endpoint.
  const picker=$('#package'), verdict=$('#verdict');
  let check=0;
  picker.addEventListener('change', async () => {
    const id=++check;
    const file=picker.files[0];
    verdict.textContent='';
    if (!file) return;
    const entries=availablePackages().filter(asset=>asset.size===file.size);
    if (!entries.length) {
      verdict.textContent='Size mismatch. This file is not a complete package from '+current.tag_name+'. Do not install it.';
      return;
    }
    if (file.size>128*1024*1024) {
      verdict.textContent='For files over 128 MiB, use the local checksum command in the guide.';
      return;
    }
    verdict.textContent='Checking SHA-256…';
    try {
      const bytes=new Uint8Array(await crypto.subtle.digest('SHA-256',await file.arrayBuffer()));
      if (id!==check) return;
      const hash=Array.from(bytes,b=>b.toString(16).padStart(2,'0')).join('');
      const match=entries.find(asset=>asset.digest==='sha256:'+hash);
      verdict.textContent=match ? 'SHA-256 matches '+match.name+'.' :
        'Checksum mismatch. Do not install this file. Download a fresh copy and try again.';
    } catch {
      if (id===check) verdict.textContent='Unable to read this file. Use the checksum command in the guide.';
    }
  });
  function show() {
    const list=availablePackages();
    const platform = list.filter(file=>file.os===selected);
    const variants = new Set(platform.map(file=>file.cpu));
    $('#processors').hidden = variants.size < 2;
    for (const option of processor.options) {
      if (option.value!=='all') option.textContent=archName(selected, option.value);
    }
    if (!variants.has(processor.value)) processor.value='all';
    const available=platform.filter(file=>processor.value==='all'||processor.value===file.cpu)
      .sort((a,b)=>Number(b.cpu===requestedCPU)-Number(a.cpu===requestedCPU));
    const area=$('#assets');
    for (const tab of all('[data-os]')) tab.setAttribute('aria-pressed',tab.dataset.os===selected);
    $('#status').textContent=list.length ? current.tag_name+(current.prerelease?' · Development prerelease':' · Stable release')+' · Hosted on GitHub Releases' : 'No verified binaries listed yet. You can build from source.';
    const cpu = selected==='windows' && processor.value!=='all' ? processor.value : requestedCPU;
    const windows=list.find(f=>f.os==='windows' && f.cpu===cpu && f.format==='-setup.exe');
    const direct=detected==='windows' && windows;
    const hero=$('#suggest'), other=$('#alternatives');
    hero.firstChild.textContent=direct?'Download for Windows '+windows.arch+' ':detected && list.some(f=>f.os===detected)?'Get SIGIL for '+names[detected]+' ':'Get SIGIL ';
    hero.href=direct?windows.browser_download_url:'#download';
    other.href=direct?'#download':'guide.html#install';
    other.textContent=direct?'More downloads & checksums ↓':'Installation guide ↗';
    $('#caution').textContent=direct && current.prerelease?'Unsigned installer. Windows may show a warning.':'';
    if (list.length) {
      $('#version').textContent=current.tag_name+(current.prerelease?' preview':'');
      $('#release-notes').href='https://github.com/'+repo+'/releases/tag/'+current.tag_name;
    }
    $('#verify').hidden=!(list.length && globalThis.crypto?.subtle);
    area.replaceChildren();
    if (!available.length) {
      area.append(node('p','No published package is listed for '+names[selected]+'. See the installation guide for source builds.'));
      return;
    }
    if (current.prerelease) area.append(node('p',{
      windows:'Unsigned Windows build. SmartScreen may warn you. Check the SHA-256 before installing.',
      macos:'Check your chip in About This Mac. Ad hoc signed without Apple notarization. Gatekeeper may block this build.',
      linux:'Unsigned Linux packages. Compare your file with the SHA-256 below before installing.'
    }[selected]));
    if (selected==='linux' && ['v0.1.0-dev.1','v0.1.0-dev.2'].includes(current.tag_name)) {
      const note=node('p','This build has a known Linux D-Bus availability issue. Upgrade to dev.3 or later. ');
      const details=node('a','Read the security notes ↗','inline');
      details.href='https://github.com/'+repo+'/blob/main/SECURITY.md';
      note.append(details);
      area.append(note);
    }
    for (const file of available) {
      const row=node('div',null,'asset'), desc=node('div');
      desc.append(node('strong',names[selected]+' '+file.arch+' · '+labels[file.format]+' · '+file.version+(file.version===current.tag_name?'':' (earlier preview)')),
        node('small','SHA-256  '+file.digest.slice(7)));
      const link=node('a','Download  '+(file.size/1048576).toFixed(1)+' MiB ↓','download');
      link.href=file.browser_download_url;
      link.setAttribute('aria-label',link.textContent+' · '+names[selected]+' '+file.arch+' · '+labels[file.format]+' · '+file.version);
      row.append(desc,link); area.append(row);
    }
  }
  processor.addEventListener('change',show);
  for (const tab of all('[data-os]')) tab.onclick=()=>{ selected=tab.dataset.os; processor.value='all'; show(); };
  show();
  // Previews come only from the manifest checked by the release workflow.
  // A stable release must cover the existing download options before it
  // can replace that manifest. GitHub can expose assets during upload.
  function completeStable(release) {
    if (release?.prerelease !== false || release.draft !== false ||
        !/^v\d+\.\d+\.\d+$/.test(release.tag_name) ||
        !Number.isFinite(Date.parse(release.published_at))) return false;
    const files=packages(release);
    if (!files.length || files.some(f=>f.state!=='uploaded')) return false;
    const key=f=>f.os+'-'+f.cpu+f.format;
    const formats=new Set(files.map(key));
    return formats.size===files.length && availablePackages().every(f=>formats.has(key(f)));
  }
  async function latest() {
    const ctrl=new AbortController(), timeout=setTimeout(()=>ctrl.abort(),6000);
    try {
      const r=await fetch('https://api.github.com/repos/'+repo+'/releases?per_page=25',
        {signal:ctrl.signal,credentials:'omit',referrerPolicy:'no-referrer'});
      if(!r.ok) return;
      const releases=await r.json();
      if (!Array.isArray(releases)) return;
      let newest=releases.filter(completeStable)
        .sort((a,b)=>Date.parse(b.published_at)-Date.parse(a.published_at))[0];
      if (!newest && releases.length===25) {
        const fallback=await fetch('https://api.github.com/repos/'+repo+'/releases/latest',
          {signal:ctrl.signal,credentials:'omit',referrerPolicy:'no-referrer'});
        if (!fallback.ok) return;
        const stable=await fallback.json();
        if (completeStable(stable)) newest=stable;
      }
      if (newest && (!current || current.prerelease ||
          Date.parse(newest.published_at)>Date.parse(current.published_at))) {
        ++check;
        picker.value='';
        verdict.textContent='';
        current=newest;
        show();
      }
    } catch {} finally {clearTimeout(timeout);}
  }
  latest();
}
if ($('#assets')) setupDownloads();
