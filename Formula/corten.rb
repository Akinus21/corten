class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.28/corten"
  version "0.0.28"
  sha256 "ebf18cd4ea021df0cc19c132ac6312138c0ccd923be22d3808e943895c997712"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.28"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "0d235e6ba3a7b0e298a1995e4bb717a73ba10268c1e4c5a07226b99cdf5f2d9e"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "80dbc967d4c740211fe1110e2ab767cf1c2b38beac3efbfc20df58065b6fd98b"
  end

  def install
    bin.install "corten"
  end

  def group_exists?(group)
    require "shellwords"
    system("/usr/bin/getent", "group", Shellwords.escape(group), out: "/dev/null")
  end

  def post_install
    # Create fuse group if it doesn't exist (needed for FUSE mounting)
    system "/usr/sbin/groupadd", "-r", "fuse" unless group_exists?("fuse")

    # Add user to fuse group for mounting permissions
    system "/usr/sbin/usermod", "-aG", "fuse", ENV["USER"]

    # Ensure user_allow_other is enabled in fuse.conf
    fuse_conf = "/etc/fuse.conf"
    if File.exist?(fuse_conf)
      content = File.read(fuse_conf)
      unless content.include?("user_allow_other")
        File.write(fuse_conf, content.gsub(/^#?\s*user_allow_other.*$/, "user_allow_other"))
      end
    end
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
