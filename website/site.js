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
  editor: 'The Rust buffer implementation, open in SIGIL.',
  palette: 'Finding history commands in the command palette.',
  search: 'Workspace search and replacement controls.'
};
for(const tab of all('[data-shot]')) tab.onclick = () => {
  for(const other of all('[data-shot]')) other.setAttribute('aria-pressed',other===tab);
  const key=tab.dataset.shot;
  $('#shot').src=key+'.webp';
  $('#shot').alt=$('#caption').textContent=captions[key];
};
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
  const mobile = /android|iphone|ipad/i.test(navigator.userAgent);
  let selected = mobile ? 'windows' : /win/i.test(ua) ? 'windows' : /mac/i.test(ua) ? 'macos' : 'linux';
  const names={windows:'Windows', macos:'macOS', linux:'Linux'};
  let current = window.sigilRelease;
  const labels={'-setup.exe':'Installer', '-portable.zip':'Portable ZIP', '.dmg':'Disk image', '.deb':'Debian / Ubuntu', '.rpm':'RPM', '.AppImage':'AppImage'};
  const matcher=/^SIGIL-([0-9a-z.-]+)-(windows|linux|macos)-(x86_64|aarch64)(-setup\.exe|-portable\.zip|\.dmg|\.deb|\.rpm|\.AppImage)$/;
  function packages(release) {
    if (!release || release.draft || !/^v\d+\.\d+\.\d+([.-][a-z0-9.-]+)?$/.test(release.tag_name)) return [];
    return (release.assets||[]).flatMap(a=>{
      const m=a.name.match(matcher);
      if(!m || m[1]!==release.tag_name.slice(1) || a.browser_download_url!==base+release.tag_name+'/'+a.name ||
          !(a.size>0) || !/^sha256:[0-9a-f]{64}$/.test(a.digest))return [];
      return [{...a,os:m[2],arch:m[3]==='x86_64'?'x64':m[2]==='macos'?'Apple Silicon':'ARM64',format:m[4]}];
    }).sort((a,b)=>Object.keys(labels).indexOf(a.format)-Object.keys(labels).indexOf(b.format));
  }
  function show() {
    const list=packages(current);
    const available=list.filter(file=>file.os===selected);
    const area=$('#assets');
    for (const tab of all('[data-os]')) tab.setAttribute('aria-pressed',tab.dataset.os===selected);
    $('#status').textContent=list.length ? current.tag_name+(current.prerelease?' · Development prerelease':' · Stable release')+' · Hosted on GitHub Releases' : 'No verified binaries listed yet. You can build from source.';
    $('#suggest').firstChild.textContent=available.length && !mobile?'Get SIGIL for '+names[selected]+' ':'Get SIGIL ';
    area.replaceChildren();
    if (!available.length) {
      area.append(node('p','No published package is listed for '+names[selected]+'. See the installation guide for source builds.'));
      return;
    }
    if (current.prerelease) area.append(node('p',{
      windows:'Unsigned Windows build. SmartScreen may warn you. Check the SHA-256 before installing.',
      macos:'Apple Silicon only. Ad hoc signed without Apple notarization. Gatekeeper may block this build.',
      linux:'Unsigned Linux packages. Compare your file with the SHA-256 below before installing.'
    }[selected]));
    for (const file of available) {
      const row=node('div',null,'asset'), desc=node('div');
      desc.append(node('strong',names[selected]+' '+file.arch+' · '+labels[file.format]),
        node('small','SHA-256  '+file.digest.slice(7)));
      const link=node('a','Download  '+(file.size/1048576).toFixed(1)+' MiB ↓','download');
      link.href=file.browser_download_url;
      link.setAttribute('aria-label','Download '+file.name);
      row.append(desc,link); area.append(row);
    }
  }
  for (const tab of all('[data-os]')) tab.onclick=()=>{ selected=tab.dataset.os; show(); };
  show();
  async function latest() {
    const ctrl=new AbortController(), timeout=setTimeout(()=>ctrl.abort(),6000);
    try {
      const r=await fetch('https://api.github.com/repos/'+repo+'/releases?per_page=25',
        {signal:ctrl.signal,credentials:'omit',referrerPolicy:'no-referrer'});
      if(!r.ok) return;
      const good=(await r.json()).filter(r=>packages(r).length);
      const newest=good.find(r=>!r.prerelease)||good[0];
      if (newest && (!current || newest.published_at > current.published_at ||
         (current.prerelease && !newest.prerelease) ||
         (newest.tag_name === current.tag_name && packages(newest).length > packages(current).length))) {
        current=newest;
        show();
      }
    } catch {} finally {clearTimeout(timeout);}
  }
  latest();
}
if ($('#assets')) setupDownloads();
