fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon.ico", "1");
        res.set("ProductName", "Mrkdwn").set("FileDescription", "Mrkdwn");
        res.compile().expect("could not add the icon");
    }
}
