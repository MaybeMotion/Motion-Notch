fn main() {
    winresource::WindowsResource::new()
        .set_icon("notch.ico")
        .set("ProductName", "MotionNotch")
        .set("CompanyName", "MaybeMotion")
        .compile()
        .unwrap();
}
