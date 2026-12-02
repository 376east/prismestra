# Qt gradient source evidence

The Rust implementation specializes the opaque, transform-free NoiseMap gradient. [Gradient implementation](../gradient.rs) Original copyrights and GPL-2.0-only OR GPL-3.0-only option are retained in the source header.

Official version-pinned sources:

- [qpaintengine_raster.cpp v6.8.3](https://github.com/qt/qtbase/blob/v6.8.3/src/gui/painting/qpaintengine_raster.cpp#L3936): QGradientCache::generateGradientColorTable, lines 3936–4112. This includes separate fixed-point path for two stops, and general interpolation path with 256 weight steps and `dpos` starting at `1.5 / 1024`.
- [qdrawhelper.cpp v6.8.3](https://github.com/qt/qtbase/blob/v6.8.3/src/gui/painting/qdrawhelper.cpp#L2989): `FIXPT_BITS` is 8; `qt_gradient_pixel_fixed` and `qt_fetch_linear_gradient_template` (lines 3094–3159). NoiseMap 100 × 1 rectangle starts at `x + 0.5`. The fetch step truncates the initial/fixed increments separately, then nearest-index lookup.
- [qdrawhelper_p.h v6.8.3](https://github.com/qt/qtbase/blob/v6.8.3/src/gui/painting/qdrawhelper_p.h): a gradient table of 1,024 entries and QRgba64 interpolate256 (each multiplyAlpha256 is truncated before addition).
- Local version-matched SDK `qt-sdk/6.8.3/msvc2022_64/include/QtGui/qrgba64.h`: QRgba64::toArgb32/div_257 for final 16-to-8-bit conversion. `include/QtGui/6.8.3/QtGui/private/qdrawhelper_p.h` supplies multiplyAlpha256/interpolate256. These installed headers were read directly.
- Our source behavior: neighboring effects-source/Effects/NoiseMap/NoiseMap.cpp::GenerateGradient: float32 color_step=1.f/n, float32 i*color_step then qreal; stops end at(n-1)/n; PadSpread; QPainter paints RGB32 image100x1, default ColorInterpolation.

The [historical native generator](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/src/lighting/fixtures/gradient-palettes-oracle.cpp) performed the same Qt QPainter operation for 8,192 deterministic palettes with sizes 1 through 8. Fixtures record n:u8 + RGBu8[n] + RGBu8[100]. Cases include repeated identical colors, black/white alternation, all-black/all-white, individual channels, greyscale and xorshift random colors. `gradient::native_arbitrary_palettes` asserts all 819,200 pixels and 2,457,600 channels exactly, with a maximum channel error of zero. Additionally the tests cover the original eight deterministic palettes and 800 pixels. This finite coverage plus direct source port does not claim exhaustive testing of all 16 million colors per stop or other Qt versions/transforms/alpha.
