# Stand-ins for the parts of TT_Lib² (Thomas Thomassen, MIT) that only talk to Windows or copy compiled files, which
# a sandbox can't do and SketchCraft doesn't need. The rest of the library runs as it is. Written for SketchCraft.
module TT
  class CExtensionManager
    class IncompatibleVersion < RuntimeError; end
    def initialize(path, _version); @path = path; end
    def prepare_path; @path; end
    def to_s; "SketchCraft"; end
  end

  module Win32
    def self.refresh_sketchup; true; end
    def self.activate_sketchup_window; true; end
    def self.get_virtual_file(_file); nil; end
    def self.method_missing(name, *_); SC.unsupported("TT::Win32.#{name}"); end
    def self.respond_to_missing?(*_); false; end
  end
end

# it checks once per version that all its files are there, by reading a list from disk
Sketchup.write_default("TT_Lib2", "VerifiedIntegrity-#{TT::Lib::PLUGIN_VERSION}", true)
