// Tiny Robot Parade
const robots = [];
const colors = [0xff5555, 0x55aaff, 0xffcc33, 0x66dd88];
const ground = new THREE.Mesh(new THREE.PlaneGeometry(12, 6), new THREE.MeshStandardMaterial({ color: 0x334455 }));
ground.rotation.x = -Math.PI / 2;
ground.position.y = -1;
scene.add(ground);
for (let i = 0; i < 4; i++) {
  const robot = new THREE.Group();
  const mat = new THREE.MeshStandardMaterial({ color: colors[i], metalness: 0.3, roughness: 0.5 });
  const body = new THREE.Mesh(new THREE.BoxGeometry(0.6, 0.7, 0.4), mat);
  body.position.y = -0.2;
  robot.add(body);
  const head = new THREE.Mesh(new THREE.BoxGeometry(0.4, 0.35, 0.35), mat);
  head.position.y = 0.35;
  robot.add(head);
  const eyeMat = new THREE.MeshBasicMaterial({ color: 0xffffff });
  for (let e = 0; e < 2; e++) {
    const eye = new THREE.Mesh(new THREE.SphereGeometry(0.05, 8, 8), eyeMat);
    eye.position.set(-0.09 + e * 0.18, 0.38, 0.18);
    robot.add(eye);
  }
  const legs = [];
  for (let j = 0; j < 2; j++) {
    const leg = new THREE.Mesh(new THREE.CylinderGeometry(0.08, 0.08, 0.4, 12), mat);
    leg.position.set(-0.15 + j * 0.3, -0.75, 0);
    robot.add(leg);
    legs.push(leg);
  }
  const antenna = new THREE.Mesh(new THREE.ConeGeometry(0.05, 0.2, 8), new THREE.MeshStandardMaterial({ color: '#ffee00' }));
  antenna.position.y = 0.62;
  robot.add(antenna);
  robot.position.set(-3 + i * 2, 0, 0);
  robot.userData = { legs: legs, phase: i * 0.7, speed: 0.8 + i * 0.1 };
  scene.add(robot);
  robots.push(robot);
}
const light = new THREE.PointLight(0xffffff, 0.8, 20);
light.position.set(0, 4, 3);
scene.add(light);
camera.position.set(0, 1.5, 7);
camera.lookAt(0, 0, 0);
return function update(t, dt) {
  for (let i = 0; i < robots.length; i++) {
    const r = robots[i];
    const p = t * 3 + r.userData.phase;
    r.position.x += dt * r.userData.speed;
    if (r.position.x > 5) { r.position.x = -5; }
    r.position.y = Math.abs(Math.sin(p)) * 0.12;
    r.userData.legs[0].rotation.x = Math.sin(p) * 0.6;
    r.userData.legs[1].rotation.x = -Math.sin(p) * 0.6;
  }
  robots.forEach((r, k) => { r.rotation.y = Math.sin(t + k) * 0.15; });
};
