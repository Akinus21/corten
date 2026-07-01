class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.27/corten"
  version "0.0.27"
  sha256 "3e2ee324d88c94a849798f5c38388005ee184389e0d1a53c1044cd0c257a53ca"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.27"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "dc858ec0d6c8cac2916d76bcd86e5bfefcb43054e8cbc42c3a9f3bf97cf76d3a"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "648b0e65a9e324bea448206e2aa4d377f3707625bff553d04a23a768700cbf39"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
