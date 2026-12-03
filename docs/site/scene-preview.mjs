const columns = 4;
const rows = 3;
const frameCount = columns * rows;
const flipMs = 420;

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
  const lights = frame.querySelectorAll('.scene-light');
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  let frames = [];
  let current = 0;
  let timer;
  let onScreen = false;
  let loading = false;
  let atlas;
  let visible = 0;
  let pointerScene = null;
  let pulses = [];

  function cancelPulse() {
    for (const pulse of pulses) pulse.cancel();
    pulses = [];
  }

  scene.addEventListener('click', event => {
    const option = event.target.closest('.scene-option');
    if (option) pointerScene = event.detail > 0 && !option.control.checked ? option.control : null;
  }, true);
  scene.addEventListener('keydown', () => { pointerScene = null; });
  scene.addEventListener('change', event => {
    if (!event.target.matches('.scene-choice')) return;
    const pointerChange = pointerScene === event.target;
    pointerScene = null;
    cancelPulse();
    if (!pointerChange || reducedMotion.matches) return;
    // Keep the same pulse through a room crossfade by lighting both masked layers together.
    pulses = Array.from(lights, light => {
      const rest = getComputedStyle(light).opacity;
      return light.animate([
        { opacity: rest }, { opacity: 1, offset: .18 }, { opacity: rest },
      ], { duration: 180, easing: 'cubic-bezier(.23, 1, .32, 1)' });
    });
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
    if (stopped) {
      cancelPulse();
      clearTimeout(timer);
      timer = undefined;
    } else if (!atlas) {
      void prepareMontage();
    } else if (timer === undefined) {
      timer = setTimeout(showNext, flipMs);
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
