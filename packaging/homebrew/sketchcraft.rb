cask "sketchcraft" do
  version "@VERSION@"
  sha256 "@DMG_SHA256@"

  url "@DMG_URL@"
  name "SketchCraft"
  desc "Free 3D modeler for drawing, shaping and presenting models"
  homepage "https://trysketchcraft.com"

  auto_updates true
  depends_on macos: ">= :catalina"

  app "SketchCraft.app"

  zap trash: [
    "~/Library/Application Support/com.jasonsutter.sketchcraft",
    "~/Library/Caches/com.jasonsutter.sketchcraft",
    "~/Library/Preferences/com.jasonsutter.sketchcraft.plist",
    "~/Library/Saved Application State/com.jasonsutter.sketchcraft.savedState",
    "~/Library/WebKit/com.jasonsutter.sketchcraft",
  ]
end
