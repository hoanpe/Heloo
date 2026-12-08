// VoxelCraft — original voxel sandbox engine (written from scratch).
// Infinite horizontal chunked terrain, AABB voxel physics, DDA raycast
// block break/place, day/night cycle. No third-party game assets.
import * as THREE from './three.module.js'; // bundled locally — the APK plays fully offline

// ---------- Config ----------
const CHUNK = 16;          // blocks per chunk (x,z)
const WORLD_H = 64;        // world height in blocks
const SEA = 27;            // sea level
const RENDER_DIST = 6;     // chunks around the player
const GRAVITY = -28;
const params = new URLSearchParams(location.search);
const SEED = (parseInt(params.get('seed') || '1337', 10) >>> 0);

// ---------- Deterministic noise (value noise + fBm) ----------
function hash2(x, z, seed = SEED) {
  let h = (x * 374761393 + z * 668265263 + seed * 974634211) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
}
function smooth(t) { return t * t * (3 - 2 * t); }
function valueNoise(x, z, seed = SEED) {
  const xi = Math.floor(x), zi = Math.floor(z);
  const xf = x - xi, zf = z - zi;
  const a = hash2(xi, zi, seed), b = hash2(xi + 1, zi, seed);
  const c = hash2(xi, zi + 1, seed), d = hash2(xi + 1, zi + 1, seed);
  const u = smooth(xf), v = smooth(zf);
  return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v; // 0..1
}
function fbm(x, z, octaves = 4, seed = SEED) {
  let sum = 0, amp = 1, freq = 1, norm = 0;
  for (let i = 0; i < octaves; i++) {
    sum += amp * valueNoise(x * freq, z * freq, seed + i * 101);
    norm += amp; amp *= 0.5; freq *= 2;
  }
  return sum / norm; // 0..1
}
function terrainHeight(x, z) {
  const base = fbm(x / 48, z / 48, 4);
  const hills = fbm(x / 13, z / 13, 3, SEED + 777);
  return Math.max(2, Math.min(WORLD_H - 14, Math.floor(18 + base * 22 + hills * 7)));
}

// ---------- Blocks ----------
export const B = { AIR:0, GRASS:1, DIRT:2, STONE:3, SAND:4, LOG:5, LEAVES:6, PLANK:7, GLASS:8, BRICK:9, WATER:10, BEDROCK:11, TORCH:12, SNOW:13 };
// Original procedural colours (no game textures are used).
const COLORS = {
  [B.GRASS]: { top:0x6abe30, side:0x7a5a34, bottom:0x7a5a34 },
  [B.DIRT]:  { all:0x7a5a34 }, [B.STONE]: { all:0x8a8a8a },
  [B.SAND]:  { all:0xddd29a }, [B.LOG]:   { top:0xa0824f, side:0x6b5230, bottom:0xa0824f },
  [B.LEAVES]:{ all:0x3f7d26 }, [B.PLANK]: { all:0xb08d57 },
  [B.GLASS]: { all:0xcfeef5 }, [B.BRICK]: { all:0x9c4a38 },
  [B.WATER]: { all:0x3f76e4 }, [B.BEDROCK]: { all:0x3a3a3a },
  [B.TORCH]: { all:0xffc93c }, [B.SNOW]: { all:0xf4f8fb },
};
const SOLID = new Set([B.GRASS,B.DIRT,B.STONE,B.SAND,B.LOG,B.LEAVES,B.PLANK,B.GLASS,B.BRICK,B.BEDROCK,B.TORCH,B.SNOW]);
const HOTBAR = [B.GRASS,B.DIRT,B.STONE,B.PLANK,B.LOG,B.LEAVES,B.SAND,B.GLASS,B.BRICK,B.TORCH];
const NAMES = { [B.GRASS]:'Cỏ',[B.DIRT]:'Đất',[B.STONE]:'Đá',[B.PLANK]:'Ván gỗ',[B.LOG]:'Gỗ',[B.LEAVES]:'Lá',[B.SAND]:'Cát',[B.GLASS]:'Kính',[B.BRICK]:'Gạch',[B.TORCH]:'Đuốc',[B.SNOW]:'Tuyết' };

// ---------- World storage ----------
const chunks = new Map();           // "cx,cz" -> Uint8Array(CHUNK*WORLD_H*CHUNK)
const edits = new Map();            // "x,y,z" -> block id (persisted)
try { for (const [k,v] of JSON.parse(localStorage.getItem('voxelcraft-edits')||'[]')) edits.set(k,v); } catch {}
const key = (cx,cz) => cx+','+cz;
const ekey = (x,y,z) => x+','+y+','+z;
function saveEdits(){ try{ localStorage.setItem('voxelcraft-edits', JSON.stringify([...edits])); }catch{} }

function generateChunk(cx, cz) {
  const data = new Uint8Array(CHUNK * WORLD_H * CHUNK);
  const idx = (x,y,z) => (y * CHUNK + z) * CHUNK + x;
  for (let x = 0; x < CHUNK; x++) for (let z = 0; z < CHUNK; z++) {
    const wx = cx * CHUNK + x, wz = cz * CHUNK + z;
    const h = terrainHeight(wx, wz);
    for (let y = 0; y <= h; y++) {
      let b = B.STONE;
      if (y === 0) b = B.BEDROCK;
      else if (y === h) b = h <= SEA + 1 ? B.SAND : B.GRASS;
      else if (y > h - 4) b = h <= SEA + 1 ? B.SAND : B.DIRT;
      data[idx(x,y,z)] = b;
    }
    for (let y = h + 1; y <= SEA; y++) data[idx(x,y,z)] = B.WATER;
    // Trees: deterministic per-column chance on grass away from chunk edges.
    if (h > SEA + 1 && x > 1 && x < CHUNK-2 && z > 1 && z < CHUNK-2 && hash2(wx, wz, SEED+42) > 0.992) {
      const th = 4 + Math.floor(hash2(wx, wz, SEED+43) * 2);
      for (let y = h + 1; y <= h + th; y++) if (y < WORLD_H) data[idx(x,y,z)] = B.LOG;
      for (let dy = th - 2; dy <= th + 1; dy++) {
        const r = dy <= th - 1 ? 2 : 1;
        for (let dx = -r; dx <= r; dx++) for (let dz = -r; dz <= r; dz++) {
          if (dx === 0 && dz === 0 && dy <= th) continue;
          if (Math.abs(dx) === r && Math.abs(dz) === r && hash2(wx+dx, wz+dz, SEED+dy) < 0.5) continue;
          const y = h + dy; if (y >= WORLD_H) continue;
          if (data[idx(x+dx,y,z+dz)] === B.AIR) data[idx(x+dx,y,z+dz)] = B.LEAVES;
        }
      }
    }
  }
  for (let x = 0; x < CHUNK; x++) for (let z = 0; z < CHUNK; z++) for (let y = 0; y < WORLD_H; y++) {
    const e = edits.get(ekey(cx*CHUNK+x, y, cz*CHUNK+z));
    if (e !== undefined) data[idx(x,y,z)] = e;
  }
  return data;
}
function getBlock(x, y, z) {
  if (y < 0 || y >= WORLD_H) return B.AIR;
  const cx = Math.floor(x / CHUNK), cz = Math.floor(z / CHUNK);
  const c = chunks.get(key(cx,cz)); if (!c) return B.AIR;
  return c[(y * CHUNK + (z - cz*CHUNK)) * CHUNK + (x - cx*CHUNK)];
}
function setBlock(x, y, z, b, record = true) {
  if (y < 0 || y >= WORLD_H) return;
  const cx = Math.floor(x / CHUNK), cz = Math.floor(z / CHUNK);
  const c = chunks.get(key(cx,cz)); if (!c) return;
  c[(y * CHUNK + (z - cz*CHUNK)) * CHUNK + (x - cx*CHUNK)] = b;
  if (record) { edits.set(ekey(x,y,z), b); saveEdits(); }
  rebuildChunk(cx, cz);
  if ((x - cx*CHUNK) === 0) rebuildChunk(cx-1, cz);
  if ((x - cx*CHUNK) === CHUNK-1) rebuildChunk(cx+1, cz);
  if ((z - cz*CHUNK) === 0) rebuildChunk(cx, cz-1);
  if ((z - cz*CHUNK) === CHUNK-1) rebuildChunk(cx, cz+1);
}
const isSolid = (x,y,z) => SOLID.has(getBlock(x,y,z));

// ---------- Rendering ----------
const scene = new THREE.Scene();
scene.background = new THREE.Color(0x87bfe8);
scene.fog = new THREE.Fog(0x87bfe8, 60, RENDER_DIST * CHUNK * 0.95);
const camera = new THREE.PerspectiveCamera(75, innerWidth/innerHeight, 0.1, 1000);
const renderer = new THREE.WebGLRenderer({ antialias:true });
renderer.setSize(innerWidth, innerHeight);
document.getElementById('app').appendChild(renderer.domElement);
scene.add(new THREE.AmbientLight(0xffffff, 0.75));
const sun = new THREE.DirectionalLight(0xffffff, 1.1); scene.add(sun); scene.add(sun.target);

const opaqueMat = new THREE.MeshLambertMaterial({ vertexColors:true });
const waterMat = new THREE.MeshLambertMaterial({ vertexColors:true, transparent:true, opacity:0.72 });
const meshes = new Map();
const FACES = [
  { d:[-1,0,0], c:[[0,1,0],[0,0,0],[0,1,1],[0,0,1]], s:'side' },   // left
  { d:[ 1,0,0], c:[[1,1,1],[1,0,1],[1,1,0],[1,0,0]], s:'side' },   // right
  { d:[0,-1,0], c:[[1,0,1],[0,0,1],[1,0,0],[0,0,0]], s:'bottom' }, // bottom
  { d:[0, 1,0], c:[[0,1,1],[1,1,1],[0,1,0],[1,1,0]], s:'top' },    // top
  { d:[0,0,-1], c:[[1,0,0],[0,0,0],[1,1,0],[0,1,0]], s:'side' },   // back
  { d:[0,0, 1], c:[[0,0,1],[1,0,1],[0,1,1],[1,1,1]], s:'side' },   // front
];
function faceColor(b, side) {
  const def = COLORS[b] || { all:0xffffff };
  const hex = def[side] ?? def.all ?? 0xffffff;
  const c = new THREE.Color(hex);
  if (b === B.TORCH) return c.multiplyScalar(1.7); // glowing look, no dynamic light cost
  if (side === 'bottom') c.multiplyScalar(0.72); else if (side === 'side') c.multiplyScalar(0.88);
  return c;
}
function buildGeometry(cx, cz, wantWater) {
  const pos = [], col = [], ind = [];
  const data = chunks.get(key(cx,cz)); if (!data) return null;
  const idx = (x,y,z) => (y * CHUNK + z) * CHUNK + x;
  for (let y = 0; y < WORLD_H; y++) for (let z = 0; z < CHUNK; z++) for (let x = 0; x < CHUNK; x++) {
    const b = data[idx(x,y,z)]; if (b === B.AIR) continue;
    const isWater = b === B.WATER; if (isWater !== wantWater) continue;
    const wx = cx*CHUNK + x, wz = cz*CHUNK + z;
    for (const f of FACES) {
      const nb = getBlock(wx + f.d[0], y + f.d[1], wz + f.d[2]);
      const visible = isWater ? (nb === B.AIR) : (nb === B.AIR || nb === B.WATER || (b !== B.GLASS && nb === B.GLASS));
      if (!visible) continue;
      const c = faceColor(b, f.s), base = pos.length / 3;
      for (const v of f.c) { pos.push(wx + v[0], y + v[1], wz + v[2]); col.push(c.r, c.g, c.b); }
      ind.push(base, base+1, base+2, base+2, base+1, base+3);
    }
  }
  if (!ind.length) return null;
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('color', new THREE.Float32BufferAttribute(col, 3));
  g.setIndex(ind); g.computeVertexNormals();
  return g;
}
function rebuildChunk(cx, cz) {
  const k = key(cx,cz);
  const old = meshes.get(k); if (old) { scene.remove(old.o, old.w); old.o.geometry.dispose(); old.w.geometry.dispose(); meshes.delete(k); }
  if (!chunks.has(k)) return;
  const og = buildGeometry(cx, cz, false), wg = buildGeometry(cx, cz, true);
  if (!og && !wg) return;
  const o = new THREE.Mesh(og || new THREE.BufferGeometry(), opaqueMat);
  const w = new THREE.Mesh(wg || new THREE.BufferGeometry(), waterMat);
  scene.add(o, w); meshes.set(k, { o, w });
}
function ensureChunks(px, pz) {
  const pcx = Math.floor(px / CHUNK), pcz = Math.floor(pz / CHUNK);
  for (let dx = -RENDER_DIST; dx <= RENDER_DIST; dx++) for (let dz = -RENDER_DIST; dz <= RENDER_DIST; dz++) {
    if (dx*dx + dz*dz > RENDER_DIST * RENDER_DIST) continue;
    const k = key(pcx+dx, pcz+dz);
    if (!chunks.has(k)) { chunks.set(k, generateChunk(pcx+dx, pcz+dz)); rebuildChunk(pcx+dx, pcz+dz); }
  }
  for (const k of [...chunks.keys()]) {
    const [cx, cz] = k.split(',').map(Number);
    if ((cx-pcx)**2 + (cz-pcz)**2 > (RENDER_DIST+2)**2) {
      const m = meshes.get(k); if (m) { scene.remove(m.o, m.w); m.o.geometry.dispose(); m.w.geometry.dispose(); meshes.delete(k); }
      chunks.delete(k);
    }
  }
}
// Highlight box + flat clouds
const hl = new THREE.LineSegments(new THREE.EdgesGeometry(new THREE.BoxGeometry(1.002,1.002,1.002)),
  new THREE.LineBasicMaterial({ color:0x000000 })); hl.visible = false; scene.add(hl);
const cloudMat = new THREE.MeshLambertMaterial({ color:0xffffff, transparent:true, opacity:0.75 });
const clouds = new THREE.Group();
for (let i = 0; i < 40; i++) {
  const m = new THREE.Mesh(new THREE.BoxGeometry(10 + hash2(i,7)*18, 1.2, 8 + hash2(i,9)*12), cloudMat);
  m.position.set(hash2(i,1)*400 - 200, WORLD_H + 14, hash2(i,2)*400 - 200); clouds.add(m);
}
scene.add(clouds);

// ---------- Player physics (AABB vs voxels, per-axis) ----------
const player = {
  pos: new THREE.Vector3(8, WORLD_H, 8), vel: new THREE.Vector3(),
  w: 0.3, h: 1.8, eye: 1.62, onGround: false, fly: false,
};
player.pos.y = terrainHeight(8, 8) + 2;
function collideAxis(axis) {
  const p = player.pos, minX = p.x - player.w, maxX = p.x + player.w;
  const minY = p.y, maxY = p.y + player.h, minZ = p.z - player.w, maxZ = p.z + player.w;
  for (let x = Math.floor(minX); x <= Math.floor(maxX - 1e-7); x++)
  for (let y = Math.floor(minY); y <= Math.floor(maxY - 1e-7); y++)
  for (let z = Math.floor(minZ); z <= Math.floor(maxZ - 1e-7); z++) {
    if (!isSolid(x,y,z)) continue;
    if (axis === 0) { p.x = player.vel.x > 0 ? x - player.w - 1e-4 : x + 1 + player.w + 1e-4; player.vel.x = 0; }
    if (axis === 1) {
      if (player.vel.y <= 0) { p.y = y + 1; player.onGround = true; } else p.y = y - player.h - 1e-4;
      player.vel.y = 0;
    }
    if (axis === 2) { p.z = player.vel.z > 0 ? z - player.w - 1e-4 : z + 1 + player.w + 1e-4; player.vel.z = 0; }
    return;
  }
}
function inWater() {
  return getBlock(Math.floor(player.pos.x), Math.floor(player.pos.y + 0.4), Math.floor(player.pos.z)) === B.WATER;
}

// ---------- Voxel raycast (Amanatides & Woo DDA) ----------
function raycast(origin, dir, maxDist = 7) {
  let x = Math.floor(origin.x), y = Math.floor(origin.y), z = Math.floor(origin.z);
  const stepX = Math.sign(dir.x), stepY = Math.sign(dir.y), stepZ = Math.sign(dir.z);
  const tdx = stepX ? Math.abs(1/dir.x) : Infinity, tdy = stepY ? Math.abs(1/dir.y) : Infinity, tdz = stepZ ? Math.abs(1/dir.z) : Infinity;
  let tmx = stepX ? ((stepX > 0 ? x + 1 - origin.x : origin.x - x) * tdx) : Infinity;
  let tmy = stepY ? ((stepY > 0 ? y + 1 - origin.y : origin.y - y) * tdy) : Infinity;
  let tmz = stepZ ? ((stepZ > 0 ? z + 1 - origin.z : origin.z - z) * tdz) : Infinity;
  let nx = 0, ny = 0, nz = 0, t = 0;
  while (t <= maxDist) {
    const b = getBlock(x, y, z);
    if (b !== B.AIR && b !== B.WATER) return { x, y, z, nx, ny, nz, block: b };
    if (tmx < tmy && tmx < tmz) { x += stepX; t = tmx; tmx += tdx; nx = -stepX; ny = nz = 0; }
    else if (tmy < tmz)        { y += stepY; t = tmy; tmy += tdy; ny = -stepY; nx = nz = 0; }
    else                       { z += stepZ; t = tmz; tmz += tdz; nz = -stepZ; nx = ny = 0; }
  }
  return null;
}

// ---------- Input ----------
let yaw = 0, pitch = 0, selected = 0;
const keys = {};
addEventListener('keydown', e => {
  keys[e.code] = true;
  if (e.code.startsWith('Digit')) { const n = +e.code.slice(5); if (n >= 1 && n <= HOTBAR.length) select(n - 1); }
  if (e.code === 'KeyF') player.fly = !player.fly;
});
addEventListener('keyup', e => keys[e.code] = false);
addEventListener('wheel', e => select((selected + (e.deltaY > 0 ? 1 : -1) + HOTBAR.length) % HOTBAR.length));
const hotbarEl = document.getElementById('hotbar');
function select(i) {
  selected = i;
  [...hotbarEl.children].forEach((el, j) => el.classList.toggle('sel', j === i));
}
HOTBAR.forEach((b, i) => {
  const d = document.createElement('div'); d.className = 'slot';
  const s = document.createElement('div'); s.className = 'swatch';
  s.style.background = '#' + new THREE.Color(COLORS[b].top ?? COLORS[b].all).getHexString();
  s.title = NAMES[b]; d.appendChild(s);
  const c = document.createElement('span'); c.className = 'count'; c.textContent = '32'; d.appendChild(c);
  d.onclick = () => select(i); hotbarEl.appendChild(d);
});
select(0);
document.getElementById('play').onclick = () => renderer.domElement.requestPointerLock();
document.addEventListener('pointerlockchange', () => {
  document.getElementById('start').style.display = document.pointerLockElement ? 'none' : 'flex';
});
addEventListener('mousemove', e => {
  if (!document.pointerLockElement) return;
  yaw -= e.movementX * 0.0022; pitch -= e.movementY * 0.0022;
  pitch = Math.max(-1.55, Math.min(1.55, pitch));
});
// ---------- Original synthesized sound effects (Web Audio, no samples) ----------
let actx = null;
function audio() { if (!actx) actx = new (window.AudioContext || window.webkitAudioContext)(); if (actx.state === 'suspended') actx.resume(); return actx; }
function noiseBurst(dur, freq, gain = 0.18, type = 'lowpass') {
  try {
    const ac = audio(), n = Math.floor(ac.sampleRate * dur);
    const buf = ac.createBuffer(1, n, ac.sampleRate), d = buf.getChannelData(0);
    for (let i = 0; i < n; i++) d[i] = (Math.random() * 2 - 1) * (1 - i / n);
    const src = ac.createBufferSource(); src.buffer = buf;
    const f = ac.createBiquadFilter(); f.type = type; f.frequency.value = freq;
    const g = ac.createGain(); g.gain.value = gain;
    src.connect(f); f.connect(g); g.connect(ac.destination); src.start();
  } catch {}
}
function blip(freq, dur = 0.07, gain = 0.12, type = 'square') {
  try {
    const ac = audio(), o = ac.createOscillator(), g = ac.createGain();
    o.type = type; o.frequency.value = freq;
    g.gain.setValueAtTime(gain, ac.currentTime);
    g.gain.exponentialRampToValueAtTime(0.001, ac.currentTime + dur);
    o.connect(g); g.connect(ac.destination); o.start(); o.stop(ac.currentTime + dur);
  } catch {}
}
// Material-flavoured original effects: pitch/depth vary by block type.
function sfxBreak(b) { if (b === B.GLASS) { blip(1900, .12, .1, 'sine'); noiseBurst(.12, 4000, .1, 'highpass'); } else if (b === B.STONE || b === B.BRICK || b === B.BEDROCK) noiseBurst(.16, 500, .22); else if (b === B.LEAVES) noiseBurst(.12, 2400, .12, 'bandpass'); else noiseBurst(.13, 900, .18); }
function sfxPlace() { blip(220, .06, .14); noiseBurst(.05, 1200, .07); }
function sfxStep() { noiseBurst(.05, 600, .045); }
function sfxSplash() { noiseBurst(.35, 900, .16); blip(300, .2, .05, 'sine'); }
function sfxDeny() { blip(140, .12, .12, 'sawtooth'); }

// ---------- Inventory: breaking yields the item, placing consumes it ----------
const inventory = new Map(HOTBAR.map(b => [b, 32]));
function refreshHotbar() {
  [...hotbarEl.children].forEach((el, i) => {
    const c = el.querySelector('.count'); if (c) c.textContent = inventory.get(HOTBAR[i]) ?? 0;
  });
}
function breakBlock(hit) {
  if (!hit || hit.block === B.BEDROCK) return;
  setBlock(hit.x, hit.y, hit.z, B.AIR);
  const drop = hit.block === B.GRASS ? B.DIRT : hit.block; // grass yields dirt, like the genre convention
  if (inventory.has(drop)) { inventory.set(drop, inventory.get(drop) + 1); refreshHotbar(); }
  sfxBreak(hit.block);
}
function placeBlock(hit) {
  if (!hit) return;
  const x = hit.x + hit.nx, y = hit.y + hit.ny, z = hit.z + hit.nz;
  const item = HOTBAR[selected];
  if ((inventory.get(item) ?? 0) <= 0) { sfxDeny(); return; }
  // Don't place inside the player's own body.
  const overlap = Math.abs(x + 0.5 - player.pos.x) < 0.8 && Math.abs(z + 0.5 - player.pos.z) < 0.8 &&
                  y >= Math.floor(player.pos.y) && y < Math.floor(player.pos.y + player.h);
  const target = getBlock(x, y, z);
  if (!overlap && (target === B.AIR || target === B.WATER)) {
    setBlock(x, y, z, item);
    inventory.set(item, inventory.get(item) - 1); refreshHotbar();
    sfxPlace();
  }
}
let holdingBreak = false;
addEventListener('mousedown', e => {
  if (!document.pointerLockElement) return;
  audio();
  if (e.button === 0) { holdingBreak = true; breakBlock(currentHit()); }
  if (e.button === 2) placeBlock(currentHit());
});
addEventListener('mouseup', e => { if (e.button === 0) holdingBreak = false; });
addEventListener('contextmenu', e => e.preventDefault());
function currentHit() {
  const dir = new THREE.Vector3(-Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), -Math.cos(yaw) * Math.cos(pitch));
  return raycast(camera.position.clone(), dir.normalize(), 7);
}

// ---------- Touch controls (phones / tablets) ----------
const isTouch = matchMedia('(pointer: coarse)').matches || 'ontouchstart' in window;
if (isTouch) document.body.classList.add('touch');
let joyX = 0, joyY = 0, touchBreak = false;
const stick = document.getElementById('stick'), knob = document.getElementById('stickKnob');
let stickId = null;
function stickMove(t) {
  const r = stick.getBoundingClientRect(), cx = r.left + r.width/2, cy = r.top + r.height/2;
  let dx = (t.clientX - cx) / (r.width/2), dy = (t.clientY - cy) / (r.height/2);
  const len = Math.hypot(dx, dy); if (len > 1) { dx /= len; dy /= len; }
  joyX = dx; joyY = dy;
  knob.style.transform = `translate(calc(-50% + ${dx*32}px), calc(-50% + ${dy*32}px))`;
}
stick.addEventListener('touchstart', e => { audio(); stickId = e.changedTouches[0].identifier; stickMove(e.changedTouches[0]); e.preventDefault(); }, { passive:false });
addEventListener('touchmove', e => {
  for (const t of e.changedTouches) if (t.identifier === stickId) stickMove(t);
}, { passive:true });
addEventListener('touchend', e => {
  for (const t of e.changedTouches) if (t.identifier === stickId) { stickId = null; joyX = joyY = 0; knob.style.transform = 'translate(-50%,-50%)'; }
});
// Look around: drag on the right half of the canvas.
let lookId = null, lookLX = 0, lookLY = 0;
renderer.domElement.addEventListener('touchstart', e => {
  audio();
  for (const t of e.changedTouches) if (t.clientX > innerWidth * 0.4 && lookId === null) { lookId = t.identifier; lookLX = t.clientX; lookLY = t.clientY; }
}, { passive:true });
renderer.domElement.addEventListener('touchmove', e => {
  for (const t of e.changedTouches) if (t.identifier === lookId) {
    yaw -= (t.clientX - lookLX) * 0.005; pitch -= (t.clientY - lookLY) * 0.005;
    pitch = Math.max(-1.55, Math.min(1.55, pitch)); lookLX = t.clientX; lookLY = t.clientY;
  }
}, { passive:true });
addEventListener('touchend', e => { for (const t of e.changedTouches) if (t.identifier === lookId) lookId = null; });
function bindHold(id, on, off) {
  const el = document.getElementById(id);
  el.addEventListener('touchstart', e => { audio(); on(); e.preventDefault(); }, { passive:false });
  el.addEventListener('touchend', e => { if (off) off(); e.preventDefault(); }, { passive:false });
}
bindHold('btnJump', () => keys.Space = true, () => keys.Space = false);
bindHold('btnBreak', () => { touchBreak = true; breakBlock(currentHit()); }, () => touchBreak = false);
bindHold('btnPlace', () => placeBlock(currentHit()));
bindHold('btnFly', () => player.fly = !player.fly);
if (isTouch) document.getElementById('play').onclick = () => {
  audio(); document.getElementById('start').style.display = 'none';
};

// ---------- Main loop ----------
const info = document.getElementById('info');
let last = performance.now(), dayT = 0.32; // 0..1, starts in the morning
let breakTimer = 0, stepTimer = 0, wasInWater = false;
function tick(now) {
  requestAnimationFrame(tick);
  const dt = Math.min(0.05, (now - last) / 1000); last = now;
  ensureChunks(player.pos.x, player.pos.z);
  // Movement
  const speed = player.fly ? 18 : (keys.ShiftLeft ? 8.5 : 4.4);
  const fwd = new THREE.Vector3(-Math.sin(yaw), 0, -Math.cos(yaw));
  const right = new THREE.Vector3(-fwd.z, 0, fwd.x);
  const move = new THREE.Vector3();
  if (keys.KeyW) move.add(fwd); if (keys.KeyS) move.sub(fwd);
  if (keys.KeyD) move.add(right); if (keys.KeyA) move.sub(right);
  if (joyX || joyY) { move.addScaledVector(fwd, -joyY); move.addScaledVector(right, joyX); }
  if (move.lengthSq() > 1) move.normalize();
  move.multiplyScalar(speed);
  const swimming = inWater() && !player.fly;
  if (player.fly) {
    player.vel.set(move.x, keys.Space ? speed : keys.ShiftLeft ? -speed : 0, move.z);
    if (keys.ShiftLeft && (keys.KeyW || keys.KeyA || keys.KeyS || keys.KeyD)) player.vel.y = 0;
  } else if (swimming) {
    player.vel.x = move.x; player.vel.z = move.z;
    player.vel.y += (keys.Space ? 22 : GRAVITY * 0.25) * dt;
    player.vel.y = Math.max(-4, Math.min(4, player.vel.y));
  } else {
    player.vel.x = move.x; player.vel.z = move.z;
    player.vel.y += GRAVITY * dt;
    if (keys.Space && player.onGround) { player.vel.y = 9.2; player.onGround = false; }
  }
  player.onGround = false;
  player.pos.x += player.vel.x * dt; collideAxis(0);
  player.pos.z += player.vel.z * dt; collideAxis(2);
  player.pos.y += player.vel.y * dt; collideAxis(1);
  if (player.pos.y < -10) { player.pos.y = terrainHeight(Math.floor(player.pos.x), Math.floor(player.pos.z)) + 2; player.vel.y = 0; }
  camera.position.set(player.pos.x, player.pos.y + player.eye, player.pos.z);
  camera.rotation.set(0, 0, 0); camera.rotateY(yaw); camera.rotateX(pitch);
  // Hold-to-break repeats, footsteps and splash (original synth effects)
  if (holdingBreak || touchBreak) { breakTimer += dt; if (breakTimer > 0.22) { breakTimer = 0; breakBlock(currentHit()); } } else breakTimer = 0.18;
  const swimmingNow = inWater();
  if (swimmingNow && !wasInWater && player.vel.y < -3) sfxSplash();
  wasInWater = swimmingNow;
  if (player.onGround && (Math.abs(player.vel.x) + Math.abs(player.vel.z)) > 1) { stepTimer += dt; if (stepTimer > 0.38) { stepTimer = 0; sfxStep(); } }
  // Highlight
  const hit = (document.pointerLockElement || isTouch) ? currentHit() : null;
  if (hit) { hl.visible = true; hl.position.set(hit.x + 0.5, hit.y + 0.5, hit.z + 0.5); } else hl.visible = false;
  // Day/night + clouds
  dayT = (dayT + dt / 240) % 1;
  const ang = dayT * Math.PI * 2;
  sun.position.set(player.pos.x + Math.cos(ang) * 80, Math.sin(ang) * 80 + 10, player.pos.z + 30);
  sun.target.position.copy(player.pos);
  const day = Math.max(0.12, Math.sin(ang) * 0.9 + 0.35);
  sun.intensity = day * 1.2;
  scene.background.setHSL(0.58, 0.55, 0.25 + day * 0.45); scene.fog.color.copy(scene.background);
  clouds.children.forEach((c, i) => { c.position.x += dt * 1.2; if (c.position.x - player.pos.x > 220) c.position.x -= 440; c.position.y = WORLD_H + 14; });
  info.textContent = `XYZ ${player.pos.x.toFixed(1)} / ${player.pos.y.toFixed(1)} / ${player.pos.z.toFixed(1)}` +
    `   •   Khối: ${NAMES[HOTBAR[selected]]}${player.fly ? '   •   Đang bay' : ''}`;
  renderer.render(scene, camera);
}
ensureChunks(player.pos.x, player.pos.z);
requestAnimationFrame(tick);
addEventListener('resize', () => {
  camera.aspect = innerWidth / innerHeight; camera.updateProjectionMatrix(); renderer.setSize(innerWidth, innerHeight);
});
