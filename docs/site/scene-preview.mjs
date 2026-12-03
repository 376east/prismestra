const roomCount = 12;
const flipMs = 420;
const sceneHoldMs = 600;
const shotMasks = new WeakMap();

function shuffleRooms(current) {
  const rooms = Array.from({ length: roomCount }, (_, index) => index + 1);
  for (let index = rooms.length - 1; index > 0; index--) {
    const other = Math.floor(Math.random() * (index + 1));
    [rooms[index], rooms[other]] = [rooms[other], rooms[index]];
  }
  if (rooms.at(-1) === current) {
    const other = Math.floor(Math.random() * (rooms.length - 1));
    [rooms[rooms.length - 1], rooms[other]] = [rooms[other], current];
  }
  return rooms;
}

async function decodeImage(url) {
  const image = new Image();
  image.alt = '';
  image.fetchPriority = 'low';
  image.src = url;
  await image.decode();
  return image;
}

async function fetchMask(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error('Room mask could not be loaded');
  return response.blob();
}

async function prepareRoom(number, tier) {
  const prefix = 'room-' + String(number).padStart(2, '0');
  const photo = new URL('./shots/rooms/' + prefix + '-' + tier + '.webp', import.meta.url);
  const mask = new URL('./shots/rooms/' + prefix + '-mask-' + tier + '.webp', import.meta.url);
  let maskUrl;
  try {
    const [image, bytes] = await Promise.all([decodeImage(photo), fetchMask(mask)]);
    maskUrl = URL.createObjectURL(bytes);
    await decodeImage(maskUrl);
    return { number, tier, image, maskUrl };
  } catch {
    if (maskUrl) URL.revokeObjectURL(maskUrl);
    // Keep the current room if either half of the new pair fails.
    return null;
  }
}

function setRoom(shot, room) {
  room.image.className = 'scene-photo';
  shot.querySelector('img')?.remove();
  shot.prepend(room.image);
  const previousMask = shotMasks.get(shot);
  shot.style.setProperty('--light-mask', 'url("' + room.maskUrl + '")');
  shotMasks.set(shot, room.maskUrl);
  if (previousMask) URL.revokeObjectURL(previousMask);
  shot.dataset.shot = String(room.number);
  shot.dataset.tier = room.tier;
  shot.classList.add('scene-room');
}

function connectScenePreview() {
  const scene = document.getElementById('scene');
  const frame = scene.querySelector('.scene-frame');
  const shots = scene.querySelectorAll('.scene-shot');
  const poster = shots[0].querySelector('picture img');
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  const wide = matchMedia('(min-width: 100rem)');
  const tier = () => wide.matches ? 'wide' : 'phone';
  let rooms = shuffleRooms(1).filter(number => number !== 1);
  let current = 1;
  let visible = 0;
  let onScreen = false;
  let posterReady = false;
  let next;
  let timer;
  let generation = 0;
  let holdUntil = 0;

  async function fitCurrentRoom() {
    const shot = shots[visible];
    const targetTier = tier();
    if (!onScreen || document.hidden || !shot.dataset.tier || shot.dataset.tier === targetTier) return;
    const previousPhoto = shot.querySelector('.scene-photo');
    const room = await prepareRoom(current, targetTier);
    if (!room) return;
    if (tier() === targetTier && shots[visible] === shot &&
        shot.querySelector('.scene-photo') === previousPhoto) {
      setRoom(shot, room);
    } else {
      URL.revokeObjectURL(room.maskUrl);
    }
  }

  function syncMotion() {
    const stopped = !onScreen || document.hidden || reducedMotion.matches;
    scene.toggleAttribute('data-motion-stopped', stopped);
    const revision = ++generation;
    clearTimeout(timer);
    if (stopped || !posterReady) return;

    const targetTier = tier();
    if (!next || next.tier !== targetTier) {
      if (!next && !rooms.length) rooms = shuffleRooms(current);
      const number = next?.number ?? rooms.pop();
      void next?.prepared.then(room => {
        if (room) URL.revokeObjectURL(room.maskUrl);
      });
      next = { number, tier: targetTier, prepared: prepareRoom(number, targetTier) };
    }
    const candidate = next;
    timer = setTimeout(async () => {
      const room = await candidate.prepared;
      if (revision !== generation || document.hidden || reducedMotion.matches) return;
      next = null;
      if (room) {
        const other = 1 - visible;
        const shot = shots[other];
        shot.querySelector('picture')?.remove();
        setRoom(shot, room);
        shots[visible].classList.remove('is-current');
        shot.classList.add('is-current');
        visible = other;
        current = room.number;
      }
      syncMotion();
    }, Math.max(flipMs, holdUntil - performance.now()));
  }

  scene.addEventListener('change', event => {
    if (!event.target.matches('.scene-choice') || reducedMotion.matches) return;
    holdUntil = performance.now() + sceneHoldMs;
    syncMotion();
  });
  const observer = new IntersectionObserver(([entry]) => {
    onScreen = entry.isIntersecting;
    void fitCurrentRoom();
    syncMotion();
  });
  observer.observe(frame);
  reducedMotion.addEventListener('change', syncMotion);
  wide.addEventListener('change', () => {
    void fitCurrentRoom();
    syncMotion();
  });
  document.addEventListener('visibilitychange', () => {
    void fitCurrentRoom();
    syncMotion();
  });
  poster.decode().catch(() => {}).then(() => {
    posterReady = true;
    syncMotion();
  });
}

connectScenePreview();
