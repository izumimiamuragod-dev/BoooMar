fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        if std::path::Path::new("assets/boooomar.ico").exists() {
            res.set_icon("assets/boooomar.ico");
        }
        res.set("ProductName", "BoooMar");
        res.set("FileDescription", "BoooMar — Game Booster & Process Manager");
        res.set("LegalCopyright", "github.com/izumimiamuragod-dev");
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            res.set_manifest(
                r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>"#,
            );
        }
        res.compile().expect("Failed to compile Windows resources");
    }
}
