class SketchcraftCli < Formula
  desc "Headless command-line version of the SketchCraft 3D modeler"
  homepage "https://trysketchcraft.com"
  url "@CLI_URL@"
  version "@VERSION@"
  sha256 "@CLI_SHA256@"
  license "MIT"

  depends_on arch: :arm64
  depends_on :macos

  def install
    bin.install "sketchcraft"
    prefix.install "THIRD-PARTY-LICENSES.txt"
  end

  test do
    assert_predicate bin/"sketchcraft", :executable?
  end
end
