const parade = new THREE.Group();
scene.add(parade);
const palette = [0xe74c3c, 0x3498db, 0x2ecc71, 0xf1c40f, 0x9b59b6];
const bots = palette.map((c, idx) => {
  const g = new THREE.Group();
  const m = new THREE.MeshPhongMaterial({ color: c, shininess: 60 });
  const torso = new THREE.Mesh(new THREE.CapsuleGeometry(0.25, 0.4, 4, 12), m);
  g.add(torso);
  const visor = new THREE.Mesh(new THREE.TorusGeometry(0.15, 0.04, 8, 16), new THREE.MeshBasicMaterial({ color: 0x111111 }));
  visor.position.set(0, 0.35, 0.22);
  g.add(visor);
  const arms = [];
  for (let s = -1; s <= 1; s += 2) {
    const arm = new THREE.Mesh(new THREE.BoxGeometry(0.08, 0.4, 0.08), m);
    arm.position.set(s * 0.35, 0.05, 0);
    g.add(arm);
    arms.push(arm);
  }
  g.position.set((idx - 2) * 1.3, 0, -idx * 0.3);
  g.userData.arms = arms;
  g.userData.offset = idx;
  parade.add(g);
  return g;
});
let tick = 0;
return function update(t, dt) {
  tick = tick + 1;
  for (const b of bots) {
    const w = Math.sin(t * 4 + b.userData.offset);
    b.userData.arms[0].rotation.x = w;
    b.userData.arms[1].rotation.x = -w;
    b.position.y = Math.max(0, w) * 0.1;
  }
  parade.position.x = Math.sin(t * 0.5) * 0.5;
  const lead = bots[tick % bots.length];
  lead.scale.setScalar(1.0);
};
