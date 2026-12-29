//! State paths for an installed MSIX or an unpackaged development build.
//! Both have separate settings and ephemeral job trees.
use mirelle_broker::Broker;
use mirelle_core::{Code, Result, diagnostics::Preferences};
use std::{
    fs,
    io::{Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER},
    Storage::Packaging::Appx::GetCurrentPackageFamilyName,
};

pub(super) struct Paths {
    config: PathBuf,
    cache: PathBuf,
    root: PathBuf,
}
fn dir(p: &Path) -> Result<()> {
    if let Err(e) = fs::create_dir(p)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    let md = fs::symlink_metadata(p)?;
    if !md.is_dir() || md.file_attributes() & 0x400 != 0 {
        return Err(Code::Access);
    }
    Ok(())
}
fn packaged() -> windows::core::Result<(PathBuf, PathBuf)> {
    use windows::{Storage::ApplicationData, Win32::System::WinRT::*};
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }?;
    struct Rt;
    impl Drop for Rt {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    let _guard = Rt;
    let app = ApplicationData::Current()?;
    Ok((
        PathBuf::from(app.LocalFolder()?.Path()?.to_os_string()),
        PathBuf::from(app.LocalCacheFolder()?.Path()?.to_os_string()),
    ))
}
impl Paths {
    pub(super) fn open() -> Result<Self> {
        let mut n = 0;
        let result = unsafe { GetCurrentPackageFamilyName(&mut n, std::ptr::null_mut()) };
        let (config, cache) = match result {
            ERROR_INSUFFICIENT_BUFFER => packaged().map_err(|_| Code::Access)?,
            APPMODEL_ERROR_NO_PACKAGE => {
                let local = std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .ok_or(Code::Access)?;
                let root = local.join("Mirelle");
                dir(&root)?;
                (root.join("LocalState"), root.join("LocalCache"))
            }
            _ => return Err(Code::Access),
        };
        dir(&config)?;
        dir(&cache)?;
        let root = config.parent().ok_or(Code::Access)?.to_owned();
        Ok(Self {
            config: config.join("settings.v1"),
            cache: cache.join("Jobs"),
            root,
        })
    }
    pub(super) fn broker(&self) -> Result<Broker> {
        let module = std::env::current_exe()?;
        let installed = module.parent().ok_or(Code::Worker)?;
        Broker::open(
            &self.cache,
            &installed.join("mirelle-worker.exe"),
            &[self.root.clone(), installed.to_owned()],
        )
    }
    pub(super) fn load(&self) -> Result<Preferences> {
        let f = match fs::File::open(&self.config) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Preferences::default()),
            _ => return Err(Code::Prefs),
        };
        let mut data = vec![];
        f.take(4).read_to_end(&mut data).map_err(|_| Code::Prefs)?;
        Preferences::decode(&data).ok_or(Code::Prefs)
    }
    pub(super) fn save(&self, prefs: Preferences) -> Result<()> {
        // The only persistent bytes are the schema number and two booleans.
        let tmp = self
            .config
            .with_extension(format!("{}.new", std::process::id()));
        let mut file = fs::File::create_new(&tmp).map_err(|_| Code::Prefs)?;
        let result = (|| {
            file.write_all(&prefs.encode())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, &self.config)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
            return Err(Code::Prefs);
        }
        Ok(())
    }
}
