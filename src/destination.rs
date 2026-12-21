use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
};

// Resolve existing symlinks even when the checkout has not been created.
pub(crate) fn resolve(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut pending = absolute
        .components()
        .map(|part| part.as_os_str().to_owned())
        .collect::<VecDeque<_>>();
    let mut resolved = PathBuf::new();
    let mut links = 0;
    while let Some(part) = pending.pop_front() {
        match part.to_str() {
            Some("/") => resolved = PathBuf::from("/"),
            Some(".") => {}
            Some("..") => {
                resolved.pop();
            }
            _ => {
                resolved.push(part);
                match fs::read_link(&resolved) {
                    Ok(target) => {
                        links += 1;
                        if links > 40 {
                            return Err(io::Error::other(format!(
                                "too many symbolic links in {}",
                                path.display()
                            )));
                        }
                        resolved.pop();
                        for component in target.components().rev() {
                            pending.push_front(component.as_os_str().to_owned());
                        }
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::NotFound
                                | io::ErrorKind::InvalidInput
                                | io::ErrorKind::NotADirectory
                        ) => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
    Ok(resolved)
}
