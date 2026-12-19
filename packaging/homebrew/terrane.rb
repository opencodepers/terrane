# PLACEHOLDER sha256 values are replaced by scripts/update-packaging.sh after
# the v1.0.0 release assets exist; see README.md "Install".
class Terrane < Formula
  desc "Native terrain studio: heightfields, erosion, masks, splat maps, node graph, editor and renders"
  homepage "https://github.com/opencodepers/terrane"
  version "1.0.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/opencodepers/terrane/releases/download/v#{version}/terrane-v#{version}-macos-arm64.tar.gz"
      sha256 "PENDING_RELEASE_SHA256"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/opencodepers/terrane/releases/download/v#{version}/terrane-v#{version}-linux-x86_64.tar.gz"
      sha256 "PENDING_RELEASE_SHA256"
    end
  end

  def install
    bin.install Dir["**/terrane"].first => "terrane"
    bin.install Dir["**/terrane-mcp"].first => "terrane-mcp"
    bin.install Dir["**/terrane-app"].first => "terrane-app"
  end

  def caveats
    <<~EOS
      The terrane-app window needs a working Vulkan, Metal or DX12 adapter (or a
      software Vulkan driver such as Mesa lavapipe on headless Linux). Window
      interaction is tested under Xvfb only, not on a real display or hardware GPU.
      Install from this formula has not been run on a real Mac or Linuxbrew machine
      by the Terrane repository; report issues at https://github.com/opencodepers/terrane/issues.
    EOS
  end

  test do
    system "#{bin}/terrane", "--version"
    system "#{bin}/terrane-app", "--version"
  end
end
