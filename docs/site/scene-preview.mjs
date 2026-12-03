const columns = 4;
const rows = 3;
const frameCount = columns * rows;
const flipMs = 420;
const sceneHoldMs = 600;

function shuffleFrames(current) {
  const frames = Array.from({ length: frameCount }, (_, index) => index);
  for (let index = frames.length - 1; index > 0; index--) {
    const other = Math.floor(Math.random() * (index + 1));
    [frames[index], frames[other]] = [frames[other], frames[index]];
  }
  if (frames.at(-1) === current) {
    const other = Math.floor(Math.random() * (frames.length - 1));
    [frames[other], frames[frames.length - 1]] = [current, frames[other]];
  }
  return frames;
}

async function loadAtlas(file) {
  const image = new Image();
  image.fetchPriority = 'low';
  image.crossOrigin = 'anonymous';
  image.src = new URL(`./shots/flipbook/${file}`, import.meta.url);
  await image.decode();
  return image;
}

function connectScenePreview() {
  const scene = document.getElementById('scene');
  const frame = scene.querySelector('.scene-frame');
  const shots = scene.querySelectorAll('.scene-shot');
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  let frames = [];
  let current = 0;
  let timer;
  let onScreen = false;
  let loading = false;
  let atlas;
  let visible = 0;
  let holdUntil = 0;

  scene.addEventListener('change', event => {
    if (!event.target.matches('.scene-choice') || reducedMotion.matches) return;
    holdUntil = performance.now() + sceneHoldMs;
    clearTimeout(timer);
    timer = undefined;
    syncMotion();
  });

  async function prepareMontage() {
    if (loading) return;
    loading = true;
    try {
      const [photo, mask] = await Promise.all([loadAtlas('rooms.webp?v=aligned'), loadAtlas('lights.webp?v=aligned')]);
      const secondPhoto = photo.cloneNode();
      await secondPhoto.decode();
      atlas = { photos: [photo, secondPhoto], mask: mask.src };
    } catch {
      // The poster and its lighting controls stay usable if the atlases fail.
      loading = false;
      return;
    }
    syncMotion();
  }

  function showNext() {
    const next = visible === 0 ? 1 : 0;
    const shot = shots[next];
    if (!frames.length) frames = shuffleFrames(current);
    current = frames.pop();
    const column = current % columns;
    const row = Math.floor(current / columns);
    shot.style.setProperty('--photo-x', `${-column / columns * 100}%`);
    shot.style.setProperty('--photo-y', `${-row / rows * 100}%`);
    shot.style.setProperty('--mask-position', `${column / (columns - 1) * 100}% ${row / (rows - 1) * 100}%`);
    shot.dataset.shot = String(current + 1);

    if (!shot.classList.contains('scene-atlas')) {
      const photo = atlas.photos[next];
      photo.className = 'scene-photo';
      photo.alt = '';
      shot.querySelector('.scene-photo')?.remove();
      shot.prepend(photo);
      shot.style.setProperty('--light-mask', `url("${atlas.mask}")`);
      shot.classList.add('scene-atlas');
    }
    shots[visible].classList.remove('is-current');
    shot.classList.add('is-current');
    visible = next;
    timer = setTimeout(showNext, flipMs);
  }

  function syncMotion() {
    const stopped = !onScreen || document.hidden || reducedMotion.matches;
    scene.toggleAttribute('data-motion-stopped', stopped);
    if (stopped) {
      clearTimeout(timer);
      timer = undefined;
    } else if (!atlas) {
      void prepareMontage();
    } else if (timer === undefined) {
      timer = setTimeout(showNext, Math.max(flipMs, holdUntil - performance.now()));
    }
  }

  const observer = new IntersectionObserver(([entry]) => {
    onScreen = entry.isIntersecting;
    syncMotion();
  });
  observer.observe(frame);
  reducedMotion.addEventListener('change', syncMotion);
  document.addEventListener('visibilitychange', syncMotion);
  syncMotion();
}

connectScenePreview();
