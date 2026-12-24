fn main() {
    pkg_config::Config::new()
        .atleast_version("4.8")
        .probe("gtk4")
        .expect("install GTK 4 development files and pkg-config to build veyra-gui");
}
