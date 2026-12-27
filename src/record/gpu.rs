//! The way of a frame on the graphics card: from the captured textures to one canvas, and
//! from there to the colors of the video. No pixel goes to the memory of the processor.

use crate::geom::Rect;
use crate::image::Image;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Media::MediaFoundation::IMFSample;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::core::*;

/// One quad over the whole viewport. `box` is the part of the texture, `white` the value of
/// normal white on an HDR display, or 0 for normal colors. The colors up to normal white
/// stay exact, as in a screenshot. A brighter color keeps its kind, so orange does not turn
/// yellow: red, green and blue become smaller together, and a little white shows the brightness.
const SHADER: &str = "
cbuffer C { float4 box; float white; float3 none; };
Texture2D pic; SamplerState smooth;
struct V { float4 pos : SV_Position; float2 uv : UV; };
V vs(uint i : SV_VertexID) {
    float2 c = float2(i & 1, i >> 1);
    V v;
    v.pos = float4(c.x * 2 - 1, 1 - c.y * 2, 0, 1);
    v.uv = lerp(box.xy, box.zw, c);
    return v;
}
float4 ps(V v) : SV_Target {
    float3 c = pic.Sample(smooth, v.uv).rgb;
    if (white > 0) {
        c = max(c / white, 0);
        float m = max(c.r, max(c.g, c.b));
        if (m > 1) c = lerp(c / m, 1, 1 - 1 / (0.05 * (m - 1) + 1));
        c = c <= 0.0031308 ? c * 12.92 : 1.055 * pow(max(c, 1e-6), 1 / 2.4) - 0.055;
    }
    return float4(c, 1);
}";

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    unsafe {
        let mut code = None;
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            None,
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            None,
        )?;
        let code: ID3DBlob = code.ok_or(Error::from(E_FAIL))?;
        let from = code.GetBufferPointer() as *const u8;
        Ok(std::slice::from_raw_parts(from, code.GetBufferSize()).to_vec())
    }
}

pub struct Gpu {
    pub d3d: ID3D11Device,
    pub rt: IDirect3DDevice,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    smooth: ID3D11SamplerState,
    numbers: ID3D11Buffer,
}

impl Gpu {
    pub fn new() -> Result<Gpu> {
        unsafe {
            let d3d = crate::gfx::d3d_device()?;
            let ctx = d3d.GetImmediateContext()?;
            // The encoder uses the same device from its own threads.
            let _ = ctx
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = d3d.cast()?;
            // A game or a video editor must not stop the recording.
            let _ = dxgi.SetGPUThreadPriority(5);
            let rt = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let (mut vs, mut ps, mut smooth, mut numbers) = (None, None, None, None);
            d3d.CreateVertexShader(&compile(s!("vs"), s!("vs_4_0"))?, None, Some(&mut vs))?;
            d3d.CreatePixelShader(&compile(s!("ps"), s!("ps_4_0"))?, None, Some(&mut ps))?;
            let how = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            d3d.CreateSamplerState(&how, Some(&mut smooth))?;
            let how = D3D11_BUFFER_DESC {
                ByteWidth: 32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            d3d.CreateBuffer(&how, None, Some(&mut numbers))?;
            let none = || Error::from(E_FAIL);
            Ok(Gpu {
                rt,
                ctx,
                vs: vs.ok_or_else(none)?,
                ps: ps.ok_or_else(none)?,
                smooth: smooth.ok_or_else(none)?,
                numbers: numbers.ok_or_else(none)?,
                d3d,
            })
        }
    }
}

/// The picture that the recording shows now.
pub struct Canvas {
    pub size: (i32, i32),
    pub tex: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
}

impl Canvas {
    pub fn new(g: &Gpu, size: (i32, i32)) -> Result<Canvas> {
        let how = D3D11_TEXTURE2D_DESC {
            Width: size.0 as u32,
            Height: size.1 as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        let (mut tex, mut view) = (None, None);
        unsafe {
            g.d3d.CreateTexture2D(&how, None, Some(&mut tex))?;
            let tex: ID3D11Texture2D = tex.ok_or(Error::from(E_FAIL))?;
            g.d3d.CreateRenderTargetView(&tex, None, Some(&mut view))?;
            let view = view.ok_or(Error::from(E_FAIL))?;
            let c = Canvas { size, tex, view };
            c.clear(g);
            Ok(c)
        }
    }

    pub fn clear(&self, g: &Gpu) {
        unsafe {
            g.ctx
                .ClearRenderTargetView(&self.view, &[0.0, 0.0, 0.0, 1.0])
        };
    }

    /// Draws the box `from` of a texture to the place `to`. `white` is that of an HDR display,
    /// or 0.
    pub fn draw(
        &self,
        g: &Gpu,
        tex: &ID3D11Texture2D,
        white: f32,
        from: Rect,
        to: Rect,
    ) -> Result<()> {
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut d);
            let (w, h) = (d.Width as f32, d.Height as f32);
            let numbers: [f32; 8] = [
                from.l as f32 / w,
                from.t as f32 / h,
                from.r as f32 / w,
                from.b as f32 / h,
                white,
                0.0,
                0.0,
                0.0,
            ];
            let mut look = None;
            g.d3d.CreateShaderResourceView(tex, None, Some(&mut look))?;
            let c = &g.ctx;
            c.UpdateSubresource(&g.numbers, 0, None, numbers.as_ptr().cast(), 0, 0);
            c.OMSetRenderTargets(Some(&[Some(self.view.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: to.l as f32,
                TopLeftY: to.t as f32,
                Width: to.w() as f32,
                Height: to.h() as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&g.vs, None);
            c.PSSetShader(&g.ps, None);
            c.VSSetConstantBuffers(0, Some(&[Some(g.numbers.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(g.numbers.clone())]));
            c.PSSetSamplers(0, Some(&[Some(g.smooth.clone())]));
            c.PSSetShaderResources(0, Some(&[look]));
            c.Draw(4, 0);
            // The captured texture goes back to Windows now.
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
            Ok(())
        }
    }

    /// The canvas as a picture.
    pub fn picture(&self, g: &Gpu, scale: f32) -> Result<Image> {
        self.keep(g)?.picture(g, scale)
    }

    /// A copy of the canvas as it is now. This is fast, because it stays on the graphics card.
    pub fn keep(&self, g: &Gpu) -> Result<Kept> {
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            self.tex.GetDesc(&mut d);
            d.Usage = D3D11_USAGE_STAGING;
            d.BindFlags = 0;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut copy = None;
            g.d3d.CreateTexture2D(&d, None, Some(&mut copy))?;
            let copy = copy.ok_or(Error::from(E_FAIL))?;
            g.ctx.CopyResource(&copy, &self.tex);
            Ok(Kept {
                tex: copy,
                size: self.size,
            })
        }
    }
}

/// A canvas as it was at one moment.
pub struct Kept {
    tex: ID3D11Texture2D,
    size: (i32, i32),
}

impl Kept {
    /// Copies the pixels to the memory. This waits for the graphics card.
    pub fn picture(&self, g: &Gpu, scale: f32) -> Result<Image> {
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            g.ctx.Map(&self.tex, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let (w, h) = self.size;
            let mut img = Image::black(w, h, scale);
            for (y, row) in img.px.chunks_exact_mut(w as usize * 4).enumerate() {
                let from = (m.pData as *const u8).add(y * m.RowPitch as usize);
                row.copy_from_slice(std::slice::from_raw_parts(from, row.len()));
            }
            g.ctx.Unmap(&self.tex, 0);
            Ok(img)
        }
    }
}

/// A texture for a frame of a video as the decoder makes it.
pub fn raw_frame(d3d: &ID3D11Device, size: (i32, i32)) -> Result<ID3D11Texture2D> {
    let how = D3D11_TEXTURE2D_DESC {
        Width: size.0 as u32,
        Height: size.1 as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_NV12,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    let mut tex = None;
    unsafe { d3d.CreateTexture2D(&how, None, Some(&mut tex))? };
    tex.ok_or(Error::from(E_FAIL))
}

/// A frame of a video, changed to the colors of the screen.
pub struct Page {
    raw: ID3D11Texture2D,
    convert: Convert,
    size: (i32, i32),
    pub canvas: Canvas,
}

impl Page {
    /// `size` is that of the video, and `to` that of the picture.
    pub fn new(g: &Gpu, size: (i32, i32), to: (i32, i32)) -> Result<Page> {
        let raw = raw_frame(&g.d3d, size)?;
        Ok(Page {
            convert: Convert::back(&g.d3d, &raw, to)?,
            raw,
            size,
            canvas: Canvas::new(g, to)?,
        })
    }
    /// Takes a decoded frame. The decoder needs its own texture for the next ones.
    pub fn take(&self, g: &Gpu, s: &IMFSample) -> Result<()> {
        let (from, i) = super::cut::texture(s)?;
        // The texture of the decoder can be a little larger than the video.
        let part = D3D11_BOX {
            right: self.size.0 as u32,
            bottom: self.size.1 as u32,
            back: 1,
            ..Default::default()
        };
        unsafe {
            g.ctx
                .CopySubresourceRegion(&self.raw, 0, 0, 0, 0, &from, i, Some(&part))
        };
        self.convert.run(&self.canvas.tex, 0)
    }
}

const SCREEN: DXGI_COLOR_SPACE_TYPE = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
const VIDEO: DXGI_COLOR_SPACE_TYPE = DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;

/// Changes a picture to the size and the colors of the video, or back, with the video part
/// of the graphics card. The colors of a video are always BT.709, also in a small one.
pub struct Convert {
    dev: ID3D11VideoDevice,
    ctx: ID3D11VideoContext,
    list: ID3D11VideoProcessorEnumerator,
    work: ID3D11VideoProcessor,
    from: ID3D11VideoProcessorInputView,
}

impl Convert {
    pub fn new(g: &Gpu, canvas: &Canvas, to: (i32, i32), fps: u32) -> Result<Convert> {
        Self::between(&g.d3d, &canvas.tex, to, fps, [SCREEN, VIDEO])
    }
    /// From frames of a video to pictures for the screen.
    pub fn back(d3d: &ID3D11Device, frame: &ID3D11Texture2D, to: (i32, i32)) -> Result<Convert> {
        Self::between(d3d, frame, to, 60, [VIDEO, SCREEN])
    }

    fn between(
        d3d: &ID3D11Device,
        from: &ID3D11Texture2D,
        to: (i32, i32),
        fps: u32,
        colors: [DXGI_COLOR_SPACE_TYPE; 2],
    ) -> Result<Convert> {
        unsafe {
            let dev: ID3D11VideoDevice = d3d.cast()?;
            let ctx: ID3D11VideoContext1 = d3d.GetImmediateContext()?.cast()?;
            let mut size = D3D11_TEXTURE2D_DESC::default();
            from.GetDesc(&mut size);
            let rate = DXGI_RATIONAL {
                Numerator: fps,
                Denominator: 1,
            };
            let how = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: size.Width,
                InputHeight: size.Height,
                OutputFrameRate: rate,
                OutputWidth: to.0 as u32,
                OutputHeight: to.1 as u32,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
            };
            let list = dev.CreateVideoProcessorEnumerator(&how)?;
            let work = dev.CreateVideoProcessor(&list, 0)?;
            // The driver must not "improve" the picture.
            ctx.VideoProcessorSetStreamAutoProcessingMode(&work, 0, false);
            ctx.VideoProcessorSetStreamFrameFormat(&work, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            ctx.VideoProcessorSetStreamColorSpace1(&work, 0, colors[0]);
            ctx.VideoProcessorSetOutputColorSpace1(&work, colors[1]);
            let how = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            let mut view = None;
            dev.CreateVideoProcessorInputView(from, &list, &how, Some(&mut view))?;
            Ok(Convert {
                dev,
                ctx: ctx.cast()?,
                list,
                work,
                from: view.ok_or(Error::from(E_FAIL))?,
            })
        }
    }

    /// Writes the present picture to picture `index` of the texture `to`.
    pub fn run(&self, to: &ID3D11Texture2D, index: u32) -> Result<()> {
        unsafe {
            let how = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2DArray: D3D11_TEX2D_ARRAY_VPOV {
                        MipSlice: 0,
                        FirstArraySlice: index,
                        ArraySize: 1,
                    },
                },
            };
            let mut out = None;
            self.dev
                .CreateVideoProcessorOutputView(to, &self.list, &how, Some(&mut out))?;
            let out = out.ok_or(Error::from(E_FAIL))?;
            let stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(self.from.clone())),
                ..Default::default()
            };
            let mut streams = [stream];
            let r = self.ctx.VideoProcessorBlt(&self.work, &out, 0, &streams);
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bright_colors_keep_their_kind() {
        // A build computer can have no graphics card.
        let Ok(g) = Gpu::new() else { return };
        let white = 3.0;
        let look = |c: [f32; 3]| {
            let px = [c[0] * white, c[1] * white, c[2] * white, 1.0];
            let how = D3D11_TEXTURE2D_DESC {
                Width: 1,
                Height: 1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let from = D3D11_SUBRESOURCE_DATA {
                pSysMem: px.as_ptr().cast(),
                SysMemPitch: 16,
                ..Default::default()
            };
            let mut tex = None;
            unsafe { g.d3d.CreateTexture2D(&how, Some(&from), Some(&mut tex)) }.unwrap();
            let canvas = Canvas::new(&g, (1, 1)).unwrap();
            let all = Rect::new(0, 0, 1, 1);
            canvas.draw(&g, &tex.unwrap(), white, all, all).unwrap();
            let px = canvas.picture(&g, 1.0).unwrap().px;
            [px[2], px[1], px[0]]
        };
        // Up to normal white, all stays exact.
        assert_eq!(look([0.0, 0.0, 0.0]), [0, 0, 0]);
        assert_eq!(look([0.5, 0.5, 0.5]), [188, 188, 188]);
        assert_eq!(look([1.0, 1.0, 1.0]), [255, 255, 255]);
        assert_eq!(look([1.0, 0.0, 0.0]), [255, 0, 0]);
        assert_eq!(look([-0.3, 1.0, -0.1]), [0, 255, 0]);
        // Brighter white and gray stay without a color.
        assert_eq!(look([4.0, 4.0, 4.0]), [255, 255, 255]);
        // Orange stays orange, and more light makes it paler.
        let [a, b] = [[3.0, 1.0, 0.2], [6.0, 2.0, 0.4]].map(look);
        println!("orange {a:?} {b:?} red {:?}", look([3.0, 0.0, 0.0]));
        assert!(a[0] == 255 && a[1] < 190 && a[2] < 130, "{a:?}");
        assert!(b[0] == 255 && b[1] > a[1] && b[2] > a[2], "{b:?}");
    }
}
