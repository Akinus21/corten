class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.39/corten"
  version "0.0.39"
  sha256 "e7d13721f60b43fe1e2eb6e86e6b2f57c444530f6117e6aee9d50b993c5239d1"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.39"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "119faa0e74e22a539d80b3487a5d80f5ce8bfd08be6d3e298c43c8eb4453a55a"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "5abfaa79081cb0e3f8fb14c2afe51362fc9eda4f90df1e7ba9be5fa1d0831157"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
