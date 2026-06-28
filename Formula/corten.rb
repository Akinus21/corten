class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.13/corten"
  version "0.0.13"
  sha256 "4f46304b824999ab322e637a092d88d98913120841a68b590cdfa9b3c7b793c6"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.13"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "dad5935d664050e27f32479fbc485c37ef226819a9876200b9379cd24f3ad3bd"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "3efe6eef914b28cd4e9970171e49035f00626208929ce8a6a325795c18b11b58"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
