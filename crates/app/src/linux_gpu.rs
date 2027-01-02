//! On Linux creating one wgpu instance with Vulkan *and* GL loads both driver
//! stacks. Only try GL if the Vulkan surface, adapter or device cannot start.
use eframe::egui_wgpu::WgpuSetup;
use std::{ffi::OsStr, os::unix::process::CommandExt, process::Command};

#[derive(Debug, PartialEq, Eq)]
pub enum Startup {
    VulkanFirst,
    ForcedGl,
    Environment,
}

impl Startup {
    pub fn select(first: Option<&OsStr>, env: Option<&OsStr>) -> Self {
        if first == Some(OsStr::new("--renderer=gl")) {
            Self::ForcedGl
        } else if env.is_some() {
            Self::Environment
        } else {
            Self::VulkanFirst
        }
    }
    pub fn options(&self, mut options: eframe::NativeOptions) -> eframe::NativeOptions {
        if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
            let mask = &mut setup.instance_descriptor.backends;
            match self {
                Self::VulkanFirst => *mask = wgpu::Backends::VULKAN,
                Self::ForcedGl => *mask = wgpu::Backends::GL,
                Self::Environment => (),
            }
        }
        options
    }
    pub fn retry(&self, err: &eframe::Error) {
        if *self != Self::VulkanFirst || !matches!(err, eframe::Error::Wgpu(_)) {
            return;
        }
        eprintln!("Vulkan initialization failed ({err}). Retrying with OpenGL.");
        // winit may create only one event loop. Re-execute the same running
        // binary once, before App::new has opened a project or begun recovery.
        // A CLI switch avoids leaking driver overrides to terminals and tasks.
        let error = Command::new("/proc/self/exe")
            .arg("--renderer=gl")
            .args(std::env::args_os().skip(1))
            .exec();
        eprintln!("Could not restart the renderer ({error})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn user_backend_and_single_retry() {
        assert_eq!(Startup::select(None, None), Startup::VulkanFirst);
        assert_eq!(
            Startup::select(
                Some(OsStr::new("--new-window")),
                Some(OsStr::new("gl,vulkan"))
            ),
            Startup::Environment
        );
        assert_eq!(
            Startup::select(Some(OsStr::new("--renderer=gl")), None),
            Startup::ForcedGl
        );
        for (start, mask) in [
            (Startup::VulkanFirst, wgpu::Backends::VULKAN),
            (Startup::ForcedGl, wgpu::Backends::GL),
        ] {
            let options = start.options(Default::default());
            let WgpuSetup::CreateNew(s) = options.wgpu_options.wgpu_setup else {
                panic!()
            };
            assert_eq!(s.instance_descriptor.backends, mask);
        }
    }
}
