const RINGS = 80;
const SEGS = 120;
const TERRAIN_SIZE = 14;
const LAVA_RADIUS = 2.2;
const STEAM_COUNT = 600;
const EMBER_COUNT = 200;
const LAVA_SEGMENTS = 64;
function terrainHeight(r, a) {
  var h = 0;
  var innerRim = Math.exp(-Math.pow((r - 1.8) * 1.5, 2)) * 3.2;
  var outerSlope = Math.max(0, (r - 2.5)) * 0.6;
  var calderaFloor = Math.max(0, 1 - r / 2.0) * 0.15;
  h += innerRim + outerSlope - calderaFloor;
  var n1 = Math.sin(a * 3.7 + 0.5) * Math.cos(r * 2.1 + 1.3) * 0.35;
  var n2 = Math.sin(a * 7.3 + r * 4.1 + 2.7) * 0.18;
  var n3 = Math.cos(a * 11.9 - r * 6.3 + 0.9) * 0.09;
  var n4 = Math.sin(a * 17.1 + r * 9.7 + 5.2) * 0.05;
  var n5 = Math.cos(a * 23.3 - r * 13.1 + 3.1) * 0.03;
  h += (n1 + n2 + n3 + n4 + n5) * (0.3 + r * 0.15);
  var ridge = Math.sin(a * 5 + r * 3) * Math.cos(a * 8 - r * 2) * 0.15;
  h += ridge * Math.max(0, r - 1.0) * 0.3;
  if (r < LAVA_RADIUS) {
    var blend = r / LAVA_RADIUS;
    h = h * blend * blend + (-0.1) * (1 - blend * blend);
  }
  return h;
}
function terrainColor(r, a, h) {
  var cr, cg, cb;
  if (r < LAVA_RADIUS * 0.7) {
    cr = 0.9; cg = 0.15; cb = 0.02;
  } else if (r < LAVA_RADIUS * 1.3) {
    var t = (r - LAVA_RADIUS * 0.7) / (LAVA_RADIUS * 0.6);
    cr = 0.9 - t * 0.5; cg = 0.15 + t * 0.1; cb = 0.02 + t * 0.03;
  } else if (r < LAVA_RADIUS * 2.0) {
    var t2 = (r - LAVA_RADIUS * 1.3) / (LAVA_RADIUS * 0.7);
    cr = 0.4 - t2 * 0.15; cg = 0.25 + t2 * 0.05; cb = 0.05 + t2 * 0.05;
  } else if (h > 2.5) {
    cr = 0.35; cg = 0.3; cb = 0.28;
  } else if (h > 1.5) {
    cr = 0.25; cg = 0.22; cb = 0.2;
  } else {
    cr = 0.18; cg = 0.16; cb = 0.14;
  }
  var nv = Math.sin(a * 13 + r * 7) * 0.5 + 0.5;
  cr += (nv - 0.5) * 0.08;
  cg += (nv - 0.5) * 0.06;
  cb += (nv - 0.5) * 0.04;
  if (r > LAVA_RADIUS && r < LAVA_RADIUS * 1.8) {
    var glow = Math.max(0, 1 - (r - LAVA_RADIUS) / (LAVA_RADIUS * 0.8));
    cr += glow * 0.3;
    cg += glow * 0.05;
  }
  return [Math.max(0, Math.min(1, cr)), Math.max(0, Math.min(1, cg)), Math.max(0, Math.min(1, cb))];
}
function buildTerrain() {
  var vertCount = (RINGS + 1) * (SEGS + 1);
  var positions = new Float32Array(vertCount * 3);
  var colors = new Float32Array(vertCount * 3);
  var idx = 0;
  for (var ri = 0; ri <= RINGS; ri++) {
    var rFrac = ri / RINGS;
    var r = rFrac * TERRAIN_SIZE * 0.5;
    for (var si = 0; si <= SEGS; si++) {
      var aFrac = si / SEGS;
      var a = aFrac * Math.PI * 2;
      var x = Math.cos(a) * r;
      var z = Math.sin(a) * r;
      var y = terrainHeight(r, a);
      positions[idx * 3] = x;
      positions[idx * 3 + 1] = y;
      positions[idx * 3 + 2] = z;
      var c = terrainColor(r, a, y);
      colors[idx * 3] = c[0];
      colors[idx * 3 + 1] = c[1];
      colors[idx * 3 + 2] = c[2];
      idx++;
    }
  }
  var indices = [];
  for (var ri2 = 0; ri2 < RINGS; ri2++) {
    for (var si2 = 0; si2 < SEGS; si2++) {
      var v0 = ri2 * (SEGS + 1) + si2;
      var v1 = v0 + 1;
      var v2 = v0 + (SEGS + 1);
      var v3 = v2 + 1;
      indices.push(v0, v2, v1);
      indices.push(v1, v2, v3);
    }
  }
  var geo = new THREE.BufferGeometry();
  geo.setAttribute('position', new THREE.BufferAttribute(positions, 3));
  geo.setAttribute('color', new THREE.BufferAttribute(colors, 3));
  geo.setIndex(indices);
  geo.computeVertexNormals();
  return geo;
}
var terrainGeo = buildTerrain();
var terrainMat = new THREE.MeshStandardMaterial({
  vertexColors: true,
  roughness: 0.85,
  metalness: 0.1,
  flatShading: false,
  side: THREE.DoubleSide
});
var terrainMesh = new THREE.Mesh(terrainGeo, terrainMat);
scene.add(terrainMesh);
var lavaGeo = new THREE.CircleGeometry(LAVA_RADIUS * 0.85, LAVA_SEGMENTS);
lavaGeo.rotateX(-Math.PI / 2);
var lavaMat = new THREE.MeshStandardMaterial({
  color: 0xff4400,
  emissive: 0xff2200,
  emissiveIntensity: 2.5,
  roughness: 0.3,
  metalness: 0.0
});
var lavaMesh = new THREE.Mesh(lavaGeo, lavaMat);
lavaMesh.position.y = -0.05;
scene.add(lavaMesh);
var lavaInnerGeo = new THREE.CircleGeometry(LAVA_RADIUS * 0.5, 48);
lavaInnerGeo.rotateX(-Math.PI / 2);
var lavaInnerMat = new THREE.MeshStandardMaterial({
  color: 0xffaa00,
  emissive: 0xffcc00,
  emissiveIntensity: 4.0,
  roughness: 0.2,
  metalness: 0.0
});
var lavaInnerMesh = new THREE.Mesh(lavaInnerGeo, lavaInnerMat);
lavaInnerMesh.position.y = -0.03;
scene.add(lavaInnerMesh);
var lavaGlowGeo = new THREE.CircleGeometry(LAVA_RADIUS * 1.2, 48);
lavaGlowGeo.rotateX(-Math.PI / 2);
var lavaGlowMat = new THREE.MeshStandardMaterial({
  color: 0xff2200,
  emissive: 0xff1100,
  emissiveIntensity: 1.5,
  roughness: 0.5,
  metalness: 0.0,
  transparent: true,
  opacity: 0.4
});
var lavaGlowMesh = new THREE.Mesh(lavaGlowGeo, lavaGlowMat);
lavaGlowMesh.position.y = -0.08;
scene.add(lavaGlowMesh);
var lavaPointLight = new THREE.PointLight(0xff4400, 3.0, 12);
lavaPointLight.position.set(0, 0.5, 0);
scene.add(lavaPointLight);
var lavaPointLight2 = new THREE.PointLight(0xffaa00, 2.0, 8);
lavaPointLight2.position.set(0, 1.0, 0);
scene.add(lavaPointLight2);
var ambientLight = new THREE.AmbientLight(0x332222, 0.5);
scene.add(ambientLight);
var dirLight = new THREE.DirectionalLight(0xffeedd, 0.6);
dirLight.position.set(5, 8, 3);
scene.add(dirLight);
var hemiLight = new THREE.HemisphereLight(0x443322, 0x111111, 0.4);
scene.add(hemiLight);
function createSteamTexture() {
  var size = 64;
  var canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  var ctx = canvas.getContext('2d');
  var grad = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  grad.addColorStop(0, 'rgba(255,255,255,0.6)');
  grad.addColorStop(0.4, 'rgba(200,200,210,0.3)');
  grad.addColorStop(1, 'rgba(180,180,190,0.0)');
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  return new THREE.CanvasTexture(canvas);
}
function createEmberTexture() {
  var size = 32;
  var canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  var ctx = canvas.getContext('2d');
  var grad = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  grad.addColorStop(0, 'rgba(255,200,50,1.0)');
  grad.addColorStop(0.3, 'rgba(255,100,10,0.8)');
  grad.addColorStop(1, 'rgba(255,30,0,0.0)');
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  return new THREE.CanvasTexture(canvas);
}
var steamTex = createSteamTexture();
var emberTex = createEmberTexture();
var steamParticles = [];
var steamGroup = new THREE.Group();
for (var sp = 0; sp < STEAM_COUNT; sp++) {
  var steamMat = new THREE.SpriteMaterial({
    map: steamTex,
    transparent: true,
    opacity: 0.0,
    depthWrite: false,
    blending: THREE.AdditiveBlending
  });
  var sprite = new THREE.Sprite(steamMat);
  var angle = Math.random() * Math.PI * 2;
  var dist = Math.random() * LAVA_RADIUS * 0.8;
  sprite.position.set(Math.cos(angle) * dist, -0.1, Math.sin(angle) * dist);
  sprite.scale.set(0.3, 0.3, 1);
  sprite.userData.angle = angle;
  sprite.userData.dist = dist;
  sprite.userData.speed = 0.3 + Math.random() * 0.6;
  sprite.userData.phase = Math.random() * 100;
  sprite.userData.maxLife = 3.0 + Math.random() * 4.0;
  sprite.userData.life = Math.random() * sprite.userData.maxLife;
  sprite.userData.driftX = (Math.random() - 0.5) * 0.15;
  sprite.userData.driftZ = (Math.random() - 0.5) * 0.15;
  steamGroup.add(sprite);
  steamParticles.push(sprite);
}
scene.add(steamGroup);
var emberParticles = [];
var emberGroup = new THREE.Group();
for (var ep = 0; ep < EMBER_COUNT; ep++) {
  var eMat = new THREE.SpriteMaterial({
    map: emberTex,
    transparent: true,
    opacity: 1.0,
    depthWrite: false,
    blending: THREE.AdditiveBlending
  });
  var eSprite = new THREE.Sprite(eMat);
  var eAngle = Math.random() * Math.PI * 2;
  var eDist = Math.random() * LAVA_RADIUS * 0.7;
  eSprite.position.set(Math.cos(eAngle) * eDist, -0.1, Math.sin(eAngle) * eDist);
  eSprite.scale.set(0.06, 0.06, 1);
  eSprite.userData.angle = eAngle;
  eSprite.userData.dist = eDist;
  eSprite.userData.speed = 0.5 + Math.random() * 1.2;
  eSprite.userData.phase = Math.random() * 100;
  eSprite.userData.maxLife = 2.0 + Math.random() * 3.0;
  eSprite.userData.life = Math.random() * eSprite.userData.maxLife;
  eSprite.userData.driftX = (Math.random() - 0.5) * 0.3;
  eSprite.userData.driftZ = (Math.random() - 0.5) * 0.3;
  emberGroup.add(eSprite);
  emberParticles.push(eSprite);
}
scene.add(emberGroup);
var lavaSurgeGeo = new THREE.TorusGeometry(LAVA_RADIUS * 0.6, 0.08, 12, 48);
lavaSurgeGeo.rotateX(Math.PI / 2);
var lavaSurgeMat = new THREE.MeshStandardMaterial({
  color: 0xff6600,
  emissive: 0xff4400,
  emissiveIntensity: 3.0,
  roughness: 0.4,
  metalness: 0.0,
  transparent: true,
  opacity: 0.7
});
var lavaSurgeMesh = new THREE.Mesh(lavaSurgeGeo, lavaSurgeMat);
lavaSurgeMesh.position.y = -0.02;
scene.add(lavaSurgeMesh);
var lavaSurgeGeo2 = new THREE.TorusGeometry(LAVA_RADIUS * 0.35, 0.05, 10, 36);
lavaSurgeGeo2.rotateX(Math.PI / 2);
var lavaSurgeMat2 = new THREE.MeshStandardMaterial({
  color: 0xffcc00,
  emissive: 0xffaa00,
  emissiveIntensity: 5.0,
  roughness: 0.3,
  metalness: 0.0,
  transparent: true,
  opacity: 0.8
});
var lavaSurgeMesh2 = new THREE.Mesh(lavaSurgeGeo2, lavaSurgeMat2);
lavaSurgeMesh2.position.y = 0.0;
scene.add(lavaSurgeMesh2);
var crackGroup = new THREE.Group();
var crackMatShared = new THREE.MeshStandardMaterial({
  color: 0xff3300,
  emissive: 0xff2200,
  emissiveIntensity: 2.0,
  roughness: 0.5,
  metalness: 0.0,
  transparent: true,
  opacity: 0.6
});
var crackMeshes = [];
for (var ci = 0; ci < 16; ci++) {
  var crackAngle = (ci / 16) * Math.PI * 2 + Math.random() * 0.3;
  var crackLen = LAVA_RADIUS * (0.8 + Math.random() * 0.6);
  var crackGeo = new THREE.BoxGeometry(0.04, 0.02, crackLen);
  var crackMesh = new THREE.Mesh(crackGeo, crackMatShared);
  crackMesh.position.set(
    Math.cos(crackAngle) * crackLen * 0.5,
    -0.04,
    Math.sin(crackAngle) * crackLen * 0.5
  );
  crackMesh.rotation.y = -crackAngle + Math.PI / 2;
  crackMesh.userData.baseOpacity = 0.3 + Math.random() * 0.4;
  crackMesh.userData.phase = Math.random() * 10;
  crackGroup.add(crackMesh);
  crackMeshes.push(crackMesh);
}
scene.add(crackGroup);
var rockGroup = new THREE.Group();
for (var rk = 0; rk < 30; rk++) {
  var rockAngle = Math.random() * Math.PI * 2;
  var rockDist = LAVA_RADIUS * 0.3 + Math.random() * LAVA_RADIUS * 1.5;
  var rockSize = 0.05 + Math.random() * 0.15;
  var rockGeo = new THREE.DodecahedronGeometry(rockSize, 0);
  var rockMat = new THREE.MeshStandardMaterial({
    color: 0x222222,
    roughness: 0.9,
    metalness: 0.1
  });
  var rockMesh = new THREE.Mesh(rockGeo, rockMat);
  var rockY = terrainHeight(rockDist, rockAngle);
  rockMesh.position.set(
    Math.cos(rockAngle) * rockDist,
    rockY + rockSize * 0.3,
    Math.sin(rockAngle) * rockDist
  );
  rockMesh.rotation.set(Math.random() * 3, Math.random() * 3, Math.random() * 3);
  rockGroup.add(rockMesh);
}
scene.add(rockGroup);
var heatHazeGeo = new THREE.SphereGeometry(LAVA_RADIUS * 1.0, 24, 16, 0, Math.PI * 2, 0, Math.PI * 0.5);
var heatHazeMat = new THREE.MeshStandardMaterial({
  color: 0xff4400,
  emissive: 0xff2200,
  emissiveIntensity: 0.5,
  transparent: true,
  opacity: 0.08,
  side: THREE.DoubleSide,
  depthWrite: false
});
var heatHazeMesh = new THREE.Mesh(heatHazeGeo, heatHazeMat);
heatHazeMesh.position.y = 0.0;
scene.add(heatHazeMesh);
var rimRockGroup = new THREE.Group();
for (var rr = 0; rr < 50; rr++) {
  var rimAngle = Math.random() * Math.PI * 2;
  var rimDist = LAVA_RADIUS * 1.2 + Math.random() * LAVA_RADIUS * 1.8;
  var rimSize = 0.08 + Math.random() * 0.25;
  var rimGeo = new THREE.DodecahedronGeometry(rimSize, 0);
  var rimMat = new THREE.MeshStandardMaterial({
    color: 0x1a1a1a,
    roughness: 0.95,
    metalness: 0.05
  });
  var rimMesh = new THREE.Mesh(rimGeo, rimMat);
  var rimY = terrainHeight(rimDist, rimAngle);
  rimMesh.position.set(
    Math.cos(rimAngle) * rimDist,
    rimY + rimSize * 0.2,
    Math.sin(rimAngle) * rimDist
  );
  rimMesh.rotation.set(Math.random() * 3, Math.random() * 3, Math.random() * 3);
  rimRockGroup.add(rimMesh);
}
scene.add(rimRockGroup);
var lavaVeinGroup = new THREE.Group();
var lavaVeinMat = new THREE.MeshStandardMaterial({
  color: 0xff5500,
  emissive: 0xff3300,
  emissiveIntensity: 1.8,
  roughness: 0.6,
  metalness: 0.0,
  transparent: true,
  opacity: 0.5
});
var lavaVeins = [];
for (var lv = 0; lv < 12; lv++) {
  var lvAngle = (lv / 12) * Math.PI * 2 + Math.random() * 0.4;
  var lvStart = LAVA_RADIUS * 0.9;
  var lvEnd = LAVA_RADIUS * 2.5 + Math.random() * 1.5;
  var lvLen = lvEnd - lvStart;
  var lvGeo = new THREE.BoxGeometry(0.03, 0.015, lvLen);
  var lvMesh = new THREE.Mesh(lvGeo, lavaVeinMat.clone());
  var lvMidR = (lvStart + lvEnd) * 0.5;
  lvMesh.position.set(
    Math.cos(lvAngle) * lvMidR,
    terrainHeight(lvMidR, lvAngle) - 0.02,
    Math.sin(lvAngle) * lvMidR
  );
  lvMesh.rotation.y = -lvAngle + Math.PI / 2;
  lvMesh.userData.phase = Math.random() * 10;
  lvMesh.userData.baseOp = 0.3 + Math.random() * 0.4;
  lavaVeinGroup.add(lvMesh);
  lavaVeins.push(lvMesh);
}
scene.add(lavaVeinGroup);
var smokeColumnGroup = new THREE.Group();
var smokeTex2 = createSteamTexture();
var smokeColumns = [];
for (var sc = 0; sc < 80; sc++) {
  var smMat = new THREE.SpriteMaterial({
    map: smokeTex2,
    transparent: true,
    opacity: 0.0,
    depthWrite: false,
    blending: THREE.NormalBlending,
    color: 0x888899
  });
  var smSprite = new THREE.Sprite(smMat);
  var smAngle = Math.random() * Math.PI * 2;
  var smDist = Math.random() * LAVA_RADIUS * 0.5;
  smSprite.position.set(Math.cos(smAngle) * smDist, -0.1, Math.sin(smAngle) * smDist);
  smSprite.scale.set(0.5, 0.5, 1);
  smSprite.userData.angle = smAngle;
  smSprite.userData.dist = smDist;
  smSprite.userData.speed = 0.2 + Math.random() * 0.4;
  smSprite.userData.phase = Math.random() * 100;
  smSprite.userData.maxLife = 5.0 + Math.random() * 6.0;
  smSprite.userData.life = Math.random() * smSprite.userData.maxLife;
  smSprite.userData.driftX = (Math.random() - 0.5) * 0.08;
  smSprite.userData.driftZ = (Math.random() - 0.5) * 0.08;
  smokeColumnGroup.add(smSprite);
  smokeColumns.push(smSprite);
}
scene.add(smokeColumnGroup);
var lavaBubbleGroup = new THREE.Group();
var lavaBubbles = [];
for (var lb = 0; lb < 25; lb++) {
  var lbSize = 0.04 + Math.random() * 0.1;
  var lbGeo = new THREE.SphereGeometry(lbSize, 8, 6);
  var lbMat = new THREE.MeshStandardMaterial({
    color: 0xff6600,
    emissive: 0xffaa00,
    emissiveIntensity: 3.0,
    roughness: 0.2,
    metalness: 0.0,
    transparent: true,
    opacity: 0.8
  });
  var lbMesh = new THREE.Mesh(lbGeo, lbMat);
  var lbAngle = Math.random() * Math.PI * 2;
  var lbDist = Math.random() * LAVA_RADIUS * 0.6;
  lbMesh.position.set(Math.cos(lbAngle) * lbDist, -0.05, Math.sin(lbAngle) * lbDist);
  lbMesh.userData.baseY = -0.05;
  lbMesh.userData.speed = 0.5 + Math.random() * 1.0;
  lbMesh.userData.phase = Math.random() * 10;
  lbMesh.userData.maxLife = 2.0 + Math.random() * 3.0;
  lbMesh.userData.life = Math.random() * lbMesh.userData.maxLife;
  lavaBubbleGroup.add(lbMesh);
  lavaBubbles.push(lbMesh);
}
scene.add(lavaBubbleGroup);
