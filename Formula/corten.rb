class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.24/corten"
  version "0.0.24"
  sha256 "5cf5f490a8d89f00cd11fe7f51bb6605353b4519bef6198cbe70d17252c85204"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.24"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "f64b5f8204085fd68d99c575bca97145e40cdf94cfae5b29ec0d593a6d224a7f"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "bec7ab8380d9ef23aea95293852552a2a6e8a2f7dc175cbb612c215678358012"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
