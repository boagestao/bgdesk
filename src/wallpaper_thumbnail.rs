// BGDesk: a while after a remote session starts, the host sends a small JPEG of its wallpaper,
// and the controller shows it on the peer card.

use hbb_common::{bail, config::PeerConfig, ResultType};
use image::ImageFormat;
use std::io::Cursor;

const MAX_SIDE: u32 = 480;
const MAX_JPEG_BYTES: usize = 128 * 1024;

/// Stores the thumbnail received from `id`. Returns whether the stored image changed.
pub fn save(id: &str, jpeg: &[u8]) -> ResultType<bool> {
    check(jpeg)?;
    PeerConfig::store_thumbnail(id, jpeg)
}

// The bytes come from the remote machine and are decoded by the UI: a small file can still
// declare huge dimensions, so both are bounded here.
fn check(jpeg: &[u8]) -> ResultType<()> {
    if jpeg.len() > MAX_JPEG_BYTES {
        bail!("wallpaper thumbnail is too big: {} bytes", jpeg.len());
    }
    let (width, height) =
        image::io::Reader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg).into_dimensions()?;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        bail!("unexpected wallpaper thumbnail size: {}x{}", width, height);
    }
    Ok(())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use host::Wallpaper;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod host {
    use super::*;
    #[cfg(not(target_os = "macos"))]
    use image::{
        codecs::jpeg::{JpegDecoder, JpegEncoder},
        DynamicImage,
    };

    /// The wallpaper of the active user, detached from the desktop settings: it can still be
    /// converted after `WallPaperRemover` cleared them.
    pub struct Wallpaper(platform::Source);

    impl Wallpaper {
        pub fn load() -> ResultType<Self> {
            if crate::platform::is_prelogin() {
                bail!("no user is logged in");
            }
            Ok(Self(platform::load()?))
        }

        pub fn into_thumbnail(self) -> ResultType<Vec<u8>> {
            let jpeg = platform::into_jpeg(self.0)?;
            check(&jpeg)?;
            Ok(jpeg)
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn to_jpeg(image: &[u8]) -> ResultType<Vec<u8>> {
        let image = if image::guess_format(image)? == ImageFormat::Jpeg {
            // Skips most of the work for the usual case, a photo much bigger than the thumbnail.
            let mut decoder = JpegDecoder::new(Cursor::new(image))?;
            decoder.scale(MAX_SIDE as _, MAX_SIDE as _)?;
            DynamicImage::from_decoder(decoder)?
        } else {
            image::io::Reader::new(Cursor::new(image))
                .with_guessed_format()?
                .decode()?
        };
        encode_jpeg(&image.thumbnail(MAX_SIDE, MAX_SIDE).to_rgb8())
    }

    #[cfg(not(target_os = "macos"))]
    fn encode_jpeg(image: &image::RgbImage) -> ResultType<Vec<u8>> {
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 75).encode_image(image)?;
        Ok(jpeg)
    }

    #[cfg(not(target_os = "macos"))]
    fn read_image(path: &std::path::Path) -> ResultType<Vec<u8>> {
        const MAX_SOURCE_BYTES: u64 = 64 * 1024 * 1024;
        let meta = std::fs::metadata(path)?;
        if !meta.is_file() || meta.len() > MAX_SOURCE_BYTES {
            bail!("unsupported wallpaper file, {} bytes", meta.len());
        }
        Ok(std::fs::read(path)?)
    }

    #[cfg(target_os = "linux")]
    mod platform {
        use super::*;
        use gtk::gdk_pixbuf::Pixbuf;
        use hbb_common::{anyhow::anyhow, log};
        use std::path::{Path, PathBuf};

        pub type Source = PathBuf;

        pub fn load() -> ResultType<Source> {
            crate::platform::linux_wallpaper::path()
        }

        pub fn into_jpeg(path: Source) -> ResultType<Vec<u8>> {
            let image = read_image(&path)?;
            to_jpeg(&image).or_else(|e| {
                log::debug!("Decoding the wallpaper with GdkPixbuf: {}", e);
                pixbuf_to_jpeg(&path)
            })
        }

        // The default wallpapers of GNOME and XFCE are JPEG XL and SVG. The desktops install the
        // GdkPixbuf loaders for the formats they use.
        fn pixbuf_to_jpeg(path: &Path) -> ResultType<Vec<u8>> {
            let side = MAX_SIDE as i32;
            let pixbuf = Pixbuf::from_file_at_scale(path, side, side, true)?;
            let (width, height) = (pixbuf.width() as u32, pixbuf.height() as u32);
            let channels = pixbuf.n_channels() as usize;
            let bytes = pixbuf.read_pixel_bytes();
            let mut rgb = Vec::with_capacity((width * height * 3) as usize);
            for row in bytes.chunks(pixbuf.rowstride() as usize) {
                for pixel in row.chunks_exact(channels).take(width as usize) {
                    rgb.extend_from_slice(&pixel[..3]);
                }
            }
            let image = image::RgbImage::from_raw(width, height, rgb)
                .ok_or_else(|| anyhow!("unexpected pixbuf layout"))?;
            encode_jpeg(&image)
        }

        #[test]
        fn decodes_other_formats_with_gdk_pixbuf() {
            let path = std::env::temp_dir().join("bgdesk-wallpaper-test.bmp");
            let image = image::RgbImage::from_pixel(961, 541, image::Rgb([200, 30, 10]));
            image.save(&path).unwrap();
            let jpeg = pixbuf_to_jpeg(&path).unwrap();
            std::fs::remove_file(&path).ok();
            let image = image::load_from_memory(&jpeg).unwrap().to_rgb8();
            assert_eq!(image.width(), 480);
            let pixel = image.get_pixel(479, image.height() - 1);
            assert!(pixel[0] > 180 && pixel[1] < 60 && pixel[2] < 40);
        }
    }

    #[cfg(target_os = "windows")]
    mod platform {
        use super::*;
        use hbb_common::anyhow::anyhow;
        use std::path::{Path, PathBuf};
        use windows::{
            core::{w, PWSTR},
            Win32::{
                Foundation::{CloseHandle, HANDLE},
                Security::{ImpersonateLoggedOnUser, RevertToSelf},
                System::{
                    Com::CoTaskMemFree,
                    Registry::{
                        RegCloseKey, RegGetValueW, RegOpenCurrentUser, HKEY, KEY_READ,
                        RRF_RT_REG_SZ,
                    },
                },
                UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
            },
        };

        pub type Source = Vec<u8>;

        // The installed server runs as LocalSystem, which has neither the user's settings nor
        // files. The user's token selects them and also keeps SYSTEM from opening a path the
        // user controls. The thread is dedicated because impersonation is a thread state.
        pub fn load() -> ResultType<Source> {
            std::thread::spawn(|| {
                let token = if crate::platform::is_root() {
                    Some(UserToken::active()?)
                } else {
                    None
                };
                read(token.as_ref().map(|t| t.0))
            })
            .join()
            .map_err(|_| anyhow!("wallpaper thread panicked"))?
        }

        pub fn into_jpeg(image: Source) -> ResultType<Vec<u8>> {
            to_jpeg(&image)
        }

        struct UserToken(HANDLE);

        impl UserToken {
            fn active() -> ResultType<Self> {
                let session = crate::platform::get_current_process_session_id()
                    .ok_or_else(|| anyhow!("no session id"))?;
                let token = crate::platform::get_user_token(session, true);
                if token.is_null() {
                    bail!("no user token for session {}", session);
                }
                Ok(Self(HANDLE(token as _)))
            }
        }

        impl Drop for UserToken {
            fn drop(&mut self) {
                unsafe {
                    RevertToSelf().ok();
                    CloseHandle(self.0).ok();
                }
            }
        }

        fn read(token: Option<HANDLE>) -> ResultType<Source> {
            let themes = roaming_app_data(token)?.join(r"Microsoft\Windows\Themes");
            if let Some(token) = token {
                unsafe { ImpersonateLoggedOnUser(token)? };
            }
            if is_solid_color() {
                bail!("the desktop uses a solid color");
            }
            read_image(&transcoded_wallpaper(&themes)?)
        }

        // Windows keeps the displayed wallpaper as a JPEG/PNG here, whatever the original format
        // or location. With one image per monitor or a slideshow it is `Transcoded_000`.
        fn transcoded_wallpaper(themes: &Path) -> ResultType<PathBuf> {
            ["TranscodedWallpaper", "Transcoded_000"]
                .iter()
                .map(|name| themes.join(name))
                .filter_map(|path| Some((std::fs::metadata(&path).ok()?.modified().ok()?, path)))
                .max()
                .map(|(_, path)| path)
                .ok_or_else(|| anyhow!("no transcoded wallpaper"))
        }

        fn roaming_app_data(token: Option<HANDLE>) -> ResultType<PathBuf> {
            unsafe {
                let path: PWSTR =
                    SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, token)?;
                let result = path.to_string();
                CoTaskMemFree(Some(path.0 as _));
                Ok(result?.into())
            }
        }

        // The transcoded file outlives a change to a solid color; the setting becomes empty.
        fn is_solid_color() -> bool {
            unsafe {
                let mut user = HKEY::default();
                if RegOpenCurrentUser(KEY_READ.0, &mut user).is_err() {
                    return false;
                }
                let mut bytes = 0;
                let result = RegGetValueW(
                    user,
                    w!(r"Control Panel\Desktop"),
                    w!("WallPaper"),
                    RRF_RT_REG_SZ,
                    None,
                    None,
                    Some(&mut bytes),
                );
                let _ = RegCloseKey(user);
                // An empty string is only its terminating null.
                result.is_ok() && bytes <= 2
            }
        }
    }

    // The generated bridge header goes into the Swift build, which must not see a second
    // declaration of Apple's functions.
    /// cbindgen:ignore
    #[cfg(target_os = "macos")]
    mod platform {
        use super::*;
        use cocoa::base::{id, nil};
        use core_foundation::{
            base::{CFType, TCFType},
            boolean::CFBoolean,
            data::CFData,
            dictionary::{CFDictionary, CFDictionaryRef},
            number::CFNumber,
            string::{CFString, CFStringRef},
            url::{CFURLRef, CFURL},
        };
        use hbb_common::anyhow::anyhow;
        use objc::{class, msg_send, rc::autoreleasepool, sel, sel_impl};
        use std::{
            ffi::{c_void, CStr},
            path::{Path, PathBuf},
        };

        pub type Source = PathBuf;

        pub fn load() -> ResultType<Source> {
            let path = wallpaper_path().ok_or_else(|| anyhow!("no wallpaper"))?;
            // Opening these would show a file access prompt to the user in the middle of a session.
            let dirs = hbb_common::directories_next::UserDirs::new();
            if is_privacy_protected(&path, dirs.as_ref().map(|dirs| dirs.home_dir())) {
                bail!("the wallpaper is in a folder protected by macOS");
            }
            Ok(path)
        }

        fn wallpaper_path() -> Option<PathBuf> {
            autoreleasepool(|| unsafe {
                let screens: id = msg_send![class!(NSScreen), screens];
                let screen: id = msg_send![screens, firstObject];
                if screen == nil {
                    return None;
                }
                let workspace: id = msg_send![class!(NSWorkspace), sharedWorkspace];
                let url: id = msg_send![workspace, desktopImageURLForScreen: screen];
                let path: id = msg_send![url, path];
                if path == nil {
                    return None;
                }
                let path: *const std::os::raw::c_char = msg_send![path, UTF8String];
                if path.is_null() {
                    return None;
                }
                Some(CStr::from_ptr(path).to_string_lossy().into_owned().into())
            })
        }

        fn is_privacy_protected(path: &Path, home: Option<&Path>) -> bool {
            path.starts_with("/Volumes")
                || home.map_or(false, |home| {
                    [
                        "Desktop",
                        "Documents",
                        "Downloads",
                        "Library/Mobile Documents",
                        "Library/CloudStorage",
                    ]
                    .iter()
                    .any(|dir| path.starts_with(home.join(dir)))
                })
        }

        type CGImageSourceRef = *const c_void;
        type CGImageDestinationRef = *const c_void;
        type CGImageRef = *const c_void;
        type CFMutableDataRef = *mut c_void;

        #[link(name = "ImageIO", kind = "framework")]
        extern "C" {
            static kCGImageSourceCreateThumbnailFromImageAlways: CFStringRef;
            static kCGImageSourceCreateThumbnailWithTransform: CFStringRef;
            static kCGImageSourceThumbnailMaxPixelSize: CFStringRef;
            static kCGImageDestinationLossyCompressionQuality: CFStringRef;

            fn CGImageSourceCreateWithURL(
                url: CFURLRef,
                options: CFDictionaryRef,
            ) -> CGImageSourceRef;
            fn CGImageSourceCreateThumbnailAtIndex(
                source: CGImageSourceRef,
                index: usize,
                options: CFDictionaryRef,
            ) -> CGImageRef;
            fn CGImageDestinationCreateWithData(
                data: CFMutableDataRef,
                uti: CFStringRef,
                count: usize,
                options: CFDictionaryRef,
            ) -> CGImageDestinationRef;
            fn CGImageDestinationAddImage(
                destination: CGImageDestinationRef,
                image: CGImageRef,
                properties: CFDictionaryRef,
            );
            fn CGImageDestinationFinalize(destination: CGImageDestinationRef) -> bool;
        }

        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            fn CFDataCreateMutable(allocator: *const c_void, capacity: isize) -> CFMutableDataRef;
        }

        unsafe fn owned(object: *const c_void, what: &str) -> ResultType<CFType> {
            if object.is_null() {
                bail!("{} failed", what);
            }
            Ok(CFType::wrap_under_create_rule(object as _))
        }

        // The system wallpapers are HEIC, which only ImageIO decodes.
        pub fn into_jpeg(path: Source) -> ResultType<Vec<u8>> {
            let url = CFURL::from_path(&path, false).ok_or_else(|| anyhow!("invalid path"))?;
            unsafe {
                let key = |key: CFStringRef| CFString::wrap_under_get_rule(key);
                let source = owned(
                    CGImageSourceCreateWithURL(url.as_concrete_TypeRef(), std::ptr::null()),
                    "CGImageSourceCreateWithURL",
                )?;
                let yes = CFBoolean::true_value().as_CFType();
                let options = CFDictionary::from_CFType_pairs(&[
                    (
                        key(kCGImageSourceCreateThumbnailFromImageAlways),
                        yes.clone(),
                    ),
                    (key(kCGImageSourceCreateThumbnailWithTransform), yes),
                    (
                        key(kCGImageSourceThumbnailMaxPixelSize),
                        CFNumber::from(MAX_SIDE as i32).as_CFType(),
                    ),
                ]);
                let image = owned(
                    CGImageSourceCreateThumbnailAtIndex(
                        source.as_CFTypeRef(),
                        0,
                        options.as_concrete_TypeRef(),
                    ),
                    "CGImageSourceCreateThumbnailAtIndex",
                )?;
                let data = owned(
                    CFDataCreateMutable(std::ptr::null(), 0),
                    "CFDataCreateMutable",
                )?;
                let destination = owned(
                    CGImageDestinationCreateWithData(
                        data.as_CFTypeRef() as _,
                        CFString::from_static_string("public.jpeg").as_concrete_TypeRef(),
                        1,
                        std::ptr::null(),
                    ),
                    "CGImageDestinationCreateWithData",
                )?;
                let properties = CFDictionary::from_CFType_pairs(&[(
                    key(kCGImageDestinationLossyCompressionQuality),
                    CFNumber::from(0.75f64).as_CFType(),
                )]);
                CGImageDestinationAddImage(
                    destination.as_CFTypeRef(),
                    image.as_CFTypeRef(),
                    properties.as_concrete_TypeRef(),
                );
                if !CGImageDestinationFinalize(destination.as_CFTypeRef()) {
                    bail!("CGImageDestinationFinalize failed");
                }
                Ok(CFData::wrap_under_get_rule(data.as_CFTypeRef() as _)
                    .bytes()
                    .to_vec())
            }
        }

        #[test]
        fn skips_folders_that_would_prompt_the_user() {
            let home = Path::new("/Users/maria");
            let protected = |path: &str| is_privacy_protected(Path::new(path), Some(home));
            assert!(protected("/Users/maria/Downloads/a.jpg"));
            assert!(protected("/Volumes/usb/a.jpg"));
            assert!(!protected("/Users/maria/Pictures/a.jpg"));
            assert!(!protected(
                "/System/Library/CoreServices/DefaultDesktop.heic"
            ));
        }
    }
}

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbImage, RgbaImage};

    fn encode(image: DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn scales_the_wallpaper_and_keeps_its_aspect_ratio() {
        for (image, format) in [
            (
                DynamicImage::ImageRgba8(RgbaImage::new(1920, 1080)),
                ImageFormat::Png,
            ),
            (
                DynamicImage::ImageRgb8(RgbImage::new(2560, 1440)),
                ImageFormat::Jpeg,
            ),
        ] {
            let jpeg = host::to_jpeg(&encode(image, format)).unwrap();
            check(&jpeg).unwrap();
            let thumbnail = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap();
            assert_eq!((thumbnail.width(), thumbnail.height()), (480, 270));
        }
    }

    #[test]
    fn rejects_unexpected_images_from_the_peer() {
        let jpeg = |w, h| {
            encode(
                DynamicImage::ImageRgb8(RgbImage::new(w, h)),
                ImageFormat::Jpeg,
            )
        };
        assert!(check(&jpeg(480, 480)).is_ok());
        assert!(check(&jpeg(4000, 10)).is_err());
        assert!(check(&encode(
            DynamicImage::ImageRgb8(RgbImage::new(8, 8)),
            ImageFormat::Png
        ))
        .is_err());
        assert!(check(&[]).is_err());
        let mut padded = jpeg(8, 8);
        padded.resize(MAX_JPEG_BYTES + 1, 0);
        assert!(check(&padded).is_err());
    }

    #[test]
    fn stores_the_thumbnail_next_to_the_peer_and_removes_both() {
        let id = "thumbnail-test.1";
        let jpeg = encode(
            DynamicImage::ImageRgb8(RgbImage::new(8, 8)),
            ImageFormat::Jpeg,
        );
        assert!(save(id, &jpeg).unwrap());
        assert!(!save(id, &jpeg).unwrap());
        let path = PeerConfig::thumbnail_path(id);
        assert_eq!(std::fs::read(&path).unwrap(), jpeg);
        PeerConfig::remove(id);
        assert!(!path.exists());
    }
}
