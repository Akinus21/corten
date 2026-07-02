class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.38/corten"
  version "0.0.38"
  sha256 "cbf0527a06f66d970e540169ed77014901d3c572704c6aa02c7dd5810f4f7198"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.38"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "db9e57ec05354600a6dd29f45e42ebfb72cae46e6ea6411aed9e7d2aa036d33f"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "f8168c9dec9702df7e0f425c2f389a37234ada0d330fdf86c6c5e580ba57eb15"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
