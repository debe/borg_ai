use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use super::counters::{Catalog, Device, Generation, Number};

pub(super) fn read(path: impl AsRef<Path>, buffer: &mut String) -> io::Result<()> {
    buffer.clear();
    File::open(path)?.read_to_string(buffer)?;
    Ok(())
}

pub(super) fn block_devices() -> Option<&'static Path> {
    cfg!(target_os = "linux").then(|| Path::new("/sys/block"))
}

/// One identity bracket for all counter sources in a batch, including all status jobs.
pub(super) fn capture<T>(catalog: &mut Catalog, root: Option<&Path>, scratch: &mut String, collect: impl FnOnce(&Catalog, &mut String) -> T) -> T {
    let Some(root) = root else { return collect(catalog, scratch) };
    let mut path = root.to_path_buf();
    Sysfs { path: &mut path, scratch }.discover(catalog);
    let samples = collect(catalog, scratch);
    Sysfs { path: &mut path, scratch }.revalidate(catalog);
    samples
}

struct Sysfs<'a> {
    path: &'a mut PathBuf,
    scratch: &'a mut String,
}

impl Sysfs<'_> {
    fn discover(&mut self, catalog: &mut Catalog) {
        let entries = fs::read_dir(&*self.path);
        catalog.available = entries.is_ok();
        let mut used = 0;
        for entry in entries.into_iter().flatten().flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else { continue };
            self.path.push(name);
            let disk = self.device();
            self.path.pop();
            if let Some((number, generation)) = disk {
                let device = slot(&mut catalog.devices, used);
                device.name.clear();
                device.name.push_str(name);
                device.number = number;
                device.generation = Some(generation);
                used += 1;
            }
        }
        catalog.devices.truncate(used);
        catalog.reindex();
    }

    fn revalidate(&mut self, catalog: &mut Catalog) {
        for disk in &mut catalog.devices {
            self.path.push(&disk.name);
            if !disk
                .generation
                .is_some_and(|generation| node(self.path) == Some(generation.node) && self.identity(generation.node) == Some((disk.number, generation)))
            {
                disk.generation = None;
            }
            self.path.pop();
        }
    }

    fn device(&mut self) -> Option<(Number, Generation)> {
        let node = node(self.path)?;
        if !self.attached() {
            return None;
        }
        self.path.push("queue");
        let nonrotational = self.field("rotational").is_ok_and(|value| value == "0");
        self.path.pop();
        if !nonrotational {
            return None;
        }
        self.identity(node)
    }

    fn identity(&mut self, seen: (u64, u64)) -> Option<(Number, Generation)> {
        let number = Number::parse(self.field("dev").ok()?)?;
        let sequence = match self.field("diskseq") {
            Ok(seq) => Some(seq.parse().ok()?),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(_) => return None,
        };
        (node(self.path)? == seen).then_some((number, Generation { node: seen, sequence }))
    }

    fn attached(&mut self) -> bool {
        // /sys/block only lists whole disks. Virtual mapper/loop disks lack a device link.
        self.path.push("device");
        let attached = self.path.metadata().is_ok();
        self.path.pop();
        attached
    }

    fn field(&mut self, name: &str) -> io::Result<&str> {
        self.path.push(name);
        let result = read(&*self.path, self.scratch);
        self.path.pop();
        result.map(|()| self.scratch.trim())
    }
}

fn node(path: &Path) -> Option<(u64, u64)> {
    let stat = path.metadata().ok()?;
    Some((stat.dev(), stat.ino()))
}

fn slot(devices: &mut Vec<Device>, i: usize) -> &mut Device {
    if i == devices.len() {
        devices.push(Device::default());
    }
    &mut devices[i]
}
