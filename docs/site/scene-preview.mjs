const roomCount = 12;
const flipMs = 420;
const sceneHoldMs = 600;
const wideStartBuffer = 4;
const wideLookahead = 6;
const wideConcurrentPairs = 2;
const historyLimit = roomCount * 2;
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
  const mask = new URL('./shots/rooms/' + prefix + '-mask-' + tier + '.webp?v=light-zones', import.meta.url);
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
  const navigation = frame.querySelector('.scene-navigation');
  const pause = navigation.querySelector('#scene-pause');
  const roomStatus = navigation.querySelector('.scene-room-status');
  const help = scene.querySelector('.scene-navigation-help');
  const russian = document.documentElement.lang === 'ru';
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
  const queue = [];
  const failed = new Set();
  let queueTier;
  let playing = false;
  let timer;
  let nextAt;
  let holdUntil = 0;
  let pausedByUser = false;
  let navigating = false;
  const history = [current];
  let historyIndex = 0;

  function showShot(index) {
    shots[visible].classList.remove('is-current');
    shots[index].classList.add('is-current');
    visible = index;
    current = Number(shots[index].dataset.shot);
  }

  function showRoom(room) {
    const other = 1 - visible;
    shots[other].querySelector('picture')?.remove();
    setRoom(shots[other], room);
    showShot(other);
  }

  function rememberRoom() {
    history.splice(historyIndex + 1, history.length, current);
    if (history.length > historyLimit) history.shift();
    historyIndex = history.length - 1;
  }

  function setPaused(paused) {
    pausedByUser = paused;
    pause.setAttribute('aria-pressed', String(paused));
    syncMotion();
  }

  function updateNavigationHelp() {
    const browse = russian ? 'Края — листать' : 'Sides to browse';
    const action = russian ? (pausedByUser ? 'Центр — продолжить' : 'Центр — пауза') :
      (pausedByUser ? 'Center to resume' : 'Center to pause');
    const text = reducedMotion.matches ? browse : browse + ' · ' + action;
    if (help.textContent !== text) help.textContent = text;
  }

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
    pause.hidden = reducedMotion.matches;
    updateNavigationHelp();
    scene.toggleAttribute('data-motion-stopped', stopped);
    clearTimeout(timer);
    const targetTier = tier();
    if (queueTier !== targetTier) {
      rooms.push(...queue.map(({ number }) => number).reverse());
      for (const { room } of queue) {
        if (room) URL.revokeObjectURL(room.maskUrl);
      }
      queue.length = 0;
      failed.clear();
      queueTier = targetTier;
      playing = false;
      nextAt = undefined;
    }
    if (stopped || pausedByUser || navigating || !posterReady) {
      nextAt = undefined;
      return;
    }

    while (queue[0] && (queue[0].room === null || queue[0].number === current)) {
      const { room } = queue.shift();
      if (room) URL.revokeObjectURL(room.maskUrl);
    }
    const wideFrames = targetTier === 'wide';
    const limit = wideFrames ? (playing ? wideLookahead : wideStartBuffer) : (playing || queue[0]?.room ? 3 : 1);
    let loading = queue.filter(entry => entry.room === undefined).length;
    while (queue.length < limit) {
      if (wideFrames && loading >= wideConcurrentPairs) break;
      if (!rooms.length) {
        if (queue.length || failed.size === roomCount) break;
        rooms = shuffleRooms(current).filter(number => !failed.has(number));
        if (rooms.length === 1 && rooms[0] === current) break;
      }
      const entry = { number: rooms.pop(), room: undefined };
      if (entry.number === current) continue;
      queue.push(entry);
      loading++;
      void prepareRoom(entry.number, targetTier).then(room => {
        if (!queue.includes(entry)) {
          if (room) URL.revokeObjectURL(room.maskUrl);
          return;
        }
        entry.room = room;
        if (!room) failed.add(entry.number);
        syncMotion();
      });
    }
    if (!queue[0]?.room) return;
    // Keep the poster moving while the wide montage builds enough of a lead.
    if (wideFrames && !playing &&
        (queue.some(entry => entry.room === undefined) || (queue.length < wideStartBuffer && rooms.length))) return;
    nextAt ??= performance.now() + flipMs;
    timer = setTimeout(() => {
      const { room } = queue.shift();
      showRoom(room);
      rememberRoom();
      playing = true;
      nextAt = performance.now() + flipMs;
      syncMotion();
    }, Math.max(0, nextAt - performance.now(), holdUntil - performance.now()));
  }

  async function stepRoom(direction) {
    if (navigating) return;
    navigating = true;
    setPaused(true);
    const targetIndex = historyIndex + direction;
    const targetTier = tier();
    const fallback = ((current - 1 + direction + roomCount) % roomCount) + 1;
    const upcoming = direction > 0 && queue.find(entry => entry.number !== current && entry.room !== null);
    const target = history[targetIndex] ?? (upcoming ? upcoming.number : fallback);

    try {
      const other = 1 - visible;
      const adjacent = shots[other];
      if (Number(adjacent.dataset.shot) === target && adjacent.dataset.tier === targetTier) {
        showShot(other);
      } else {
        const queuedIndex = queue.findIndex(entry => entry.number === target && entry.room);
        const room = queuedIndex >= 0 ? queue.splice(queuedIndex, 1)[0].room : await prepareRoom(target, targetTier);
        if (!room) {
          roomStatus.textContent = russian
            ? 'Не удалось загрузить комнату'
            : 'Could not load the room';
          return;
        }
        if (tier() !== targetTier) {
          URL.revokeObjectURL(room.maskUrl);
          return;
        }
        showRoom(room);
      }

      if (targetIndex < 0) {
        history.unshift(current);
        if (history.length > historyLimit) history.pop();
      } else if (targetIndex >= history.length) {
        rememberRoom();
      } else {
        historyIndex = targetIndex;
      }
      roomStatus.textContent = russian
        ? `Комната ${current} из ${roomCount}`
        : `Room ${current} of ${roomCount}`;
    } finally {
      navigating = false;
      syncMotion();
    }
  }

  navigation.querySelector('#scene-previous').addEventListener('click', () => void stepRoom(-1));
  navigation.querySelector('#scene-next').addEventListener('click', () => void stepRoom(1));
  pause.addEventListener('click', () => setPaused(!pausedByUser));
  navigation.addEventListener('keydown', event => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    void stepRoom(event.key === 'ArrowLeft' ? -1 : 1);
  });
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
    navigation.hidden = false;
    help.hidden = false;
    syncMotion();
  });
}

connectScenePreview();
