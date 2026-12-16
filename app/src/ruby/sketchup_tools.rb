# The interactive and reading side of SketchUp's Ruby API, on top of sketchup.rb:
# the model as it was when the script started (read-only copy), Sketchup::Tool and
# its mouse/keyboard events, the view and input points, observers, UI::HtmlDialog,
# timers, Follow Me and textures.
#
# Nothing here reaches outside the sandbox. A tool is run by feeding it events (the
# app sends mouse and key events as they happen; tests send a list): the script is
# loaded, the tool activated, each event delivered, and what the tool did is the
# journal, as for any other script. Dialogs are recorded (their HTML, what the script
# sent them) and their callbacks are called by events.

# String#unpack and Array#pack for the common integer and string directives (Opal's own ships only with its
# compiler): a, A, C, c, S, s, v, n, L, l, V, N, U, with a count or *
class String
  def unpack(fmt)
    bytes = each_char.map { |c| c.ord & 0xff }
    out = []
    pos = 0
    fmt.to_s.scan(/([a-zA-Z])(\*|\d+)?/).each do |d, n|
      case d
      when "a", "A"
        len = n == "*" ? bytes.length - pos : (n || 1).to_i
        s = bytes[pos, len].to_a.map(&:chr).join
        out << (d == "A" ? s.sub(/[ \0]+\z/, "") : s)
        pos += len
      when "U"
        cnt = n == "*" ? -1 : (n || 1).to_i
        chars.each_with_index { |c, i| break if cnt >= 0 && i >= cnt; out << c.ord }
      else
        size = { "C" => 1, "c" => 1, "S" => 2, "s" => 2, "v" => 2, "n" => 2, "L" => 4, "l" => 4, "V" => 4, "N" => 4 }[d]
        raise ArgumentError, "unpack(#{d}) isn't supported in SketchCraft yet" unless size
        cnt = n == "*" ? (bytes.length - pos) / size : (n || 1).to_i
        cnt.times do
          break if pos + size > bytes.length
          v = 0
          size.times { |k| v += bytes[pos + k] * (256**(d == "n" || d == "N" ? size - 1 - k : k)) }
          pos += size
          v -= 256**size if "csl".include?(d) && v >= 2**(8 * size - 1)
          out << v
        end
      end
    end
    out
  end
end

class Array
  def pack(fmt)
    items = dup
    out = [] # (a Ruby string can't grow in place here)
    fmt.to_s.scan(/([a-zA-Z])(\*|\d+)?/).each do |d, n|
      case d
      when "a", "A"
        s = items.shift.to_s
        len = n == "*" ? s.length : (n || 1).to_i
        out << s.ljust(len, d == "A" ? " " : "\0")[0, len]
      when "U"
        cnt = n == "*" ? items.length : (n || 1).to_i
        cnt.times { out << items.shift.chr }
      when "P", "p"
        # a pointer: there is none, but its size is how scripts tell 64 bits from 32
        items.shift
        out << "\0" * 8
      else
        size = { "C" => 1, "c" => 1, "S" => 2, "s" => 2, "v" => 2, "n" => 2, "L" => 4, "l" => 4, "V" => 4, "N" => 4 }[d]
        raise ArgumentError, "pack(#{d}) isn't supported in SketchCraft yet" unless size
        cnt = n == "*" ? items.length : (n || 1).to_i
        cnt.times do
          v = items.shift.to_i % (256**size)
          bs = (0...size).map { |k| (v / (256**k)) % 256 }
          bs = bs.reverse if d == "n" || d == "N"
          bs.each { |b| out << b.chr }
        end
      end
    end
    out.join
  end
end

module SC
  KEYS = {}

  # the model changed while a tool was in use: read it again. What the script made is in it now as the model's own;
  # the selection stays what it was.
  def self.reseed(snap)
    model = Sketchup.active_model
    picked = model.selection.to_a.dup
    `globalThis.__model = #{snap}; globalThis.__selection = []`
    SC.seed_model(model)
    model.selection.replace_silently(picked.map { |e| e.real_id ? entity_by_id(e.real_id) : e }.compact)
  end

  # what the script keeps between runs: attributes on the model (saved in the file), and write_default (on this computer).
  # `saved_out` has them as JSON text when they changed, else nil
  def self.saved(what)
    (@saved ||= {})[what] ||= begin
      text = `(globalThis.__saved || {})[#{what}] || ""`
      text.empty? ? {} : JSON.parse(text)
    end
  end

  def self.saved_out(what)
    h = (@saved ||= {})[what]
    return nil if h.nil?
    now = JSON.generate(plain(h))
    was = (@saved_was ||= {})[what] || `(globalThis.__saved || {})[#{what}] || "{}"`
    return nil if now == was
    @saved_was[what] = now
    now
  end

  # only what a file can hold: numbers, text, true/false and lists of them
  def self.plain(v)
    case v
    when Hash then v.each_with_object({}) { |(k, x), o| o[k.to_s] = plain(x) unless x.nil? }
    when Array then v.map { |x| plain(x) }
    when String, Symbol then v.to_s
    when true, false then v
    when Numeric then v.to_f.finite? ? (v == v.to_i ? v.to_i : v.to_f) : nil
    when Geom::Point3d, Geom::Vector3d then v.to_a
    end
  end

  # what the tool draws now, as lines (metres) for the app to show
  def self.draw_now
    `globalThis.__draw = []`
    t = @tool
    t.draw(view) if t && t.respond_to?(:draw)
  end

  def self.key(p); "#{(p.x * 1000).round},#{(p.y * 1000).round},#{(p.z * 1000).round}"; end

  # tell each observer (that has the method) what happened
  def self.notify(list, meth, *args)
    list.dup.each { |o| o.__send__(meth, *args) if o.respond_to?(meth) }
  end

  @status = nil
  def self.status=(t); @status = t; `globalThis.__status = #{t.to_s}`; end

  def self.view; @view ||= Sketchup::View.new; end
  def self.tool; @tool; end
  def self.tool?; !@tool.nil?; end
  def self.tool=(t); @tool = t; end
  def self.dialogs; @dialogs ||= []; end
  def self.timers; @timers ||= {}; end
  def self.defaults; saved("defaults"); end

  def self.at(ev)
    a = `#{ev}.at`
    return nil if `#{a} == null`
    Geom::Point3d.new(`#{a}[0]` / M_PER_IN, `#{a}[1]` / M_PER_IN, `#{a}[2]` / M_PER_IN)
  end

  # deliver the app's events (mouse, keys, selection, dialog calls, timers) to what the script set up
  def self.dispatch(events)
    events.each do |ev|
      t = `#{ev}.type`.to_s
      if t == "model"
        reseed(`#{ev}.model`)
        next
      end
      v = view
      v.look(`#{ev}.view`) if `#{ev}.view != null`
      v.point = SC.at(ev) if SC.at(ev)
      x = (`#{ev}.x` || 0).to_i
      y = (`#{ev}.y` || 0).to_i
      flags = (`#{ev}.flags` || 0).to_i
      v.cursor = [x, y]
      v.pick_ids = (`#{ev}.pick` || [])
      tl = @tool
      case t
      when "mouse_move" then tl.onMouseMove(flags, x, y, v) if tl && tl.respond_to?(:onMouseMove)
      when "lbutton_down" then tl.onLButtonDown(flags, x, y, v) if tl && tl.respond_to?(:onLButtonDown)
      when "lbutton_up" then tl.onLButtonUp(flags, x, y, v) if tl && tl.respond_to?(:onLButtonUp)
      when "double_click" then tl.onLButtonDoubleClick(flags, x, y, v) if tl && tl.respond_to?(:onLButtonDoubleClick)
      when "rbutton_down" then tl.onRButtonDown(flags, x, y, v) if tl && tl.respond_to?(:onRButtonDown)
      when "rbutton_up" then tl.onRButtonUp(flags, x, y, v) if tl && tl.respond_to?(:onRButtonUp)
      when "key_down" then tl.onKeyDown(`#{ev}.key`.to_i, (`#{ev}.repeat` || 1).to_i, flags, v) if tl && tl.respond_to?(:onKeyDown)
      when "key_up" then tl.onKeyUp(`#{ev}.key`.to_i, 1, flags, v) if tl && tl.respond_to?(:onKeyUp)
      when "return" then tl.onReturn(v) if tl && tl.respond_to?(:onReturn)
      when "cancel" then tl.onCancel((`#{ev}.reason` || 0).to_i, v) if tl && tl.respond_to?(:onCancel)
      when "user_text" then tl.onUserText(`#{ev}.text`.to_s, v) if tl && tl.respond_to?(:onUserText)
      when "suspend" then tl.suspend(v) if tl && tl.respond_to?(:suspend)
      when "resume" then tl.resume(v) if tl && tl.respond_to?(:resume)
      when "selection"
        ids = (`#{ev}.ids` || [])
        items = ids.map { |i| entity_by_id(i) || Sketchup::Selected.new(i, "", "face") }
        Sketchup.active_model.selection.replace(items)
      when "dialog"
        d = dialogs[`#{ev}.id`.to_i]
        raise "no dialog #{`#{ev}.id`}" unless d
        d.call_back(`#{ev}.name`.to_s, `#{ev}.params`.to_s)
      when "tick"
        timers.values.each { |tm| tm.fire }
      when "undo" then SC.notify(Sketchup.active_model.observers, :onTransactionUndo, Sketchup.active_model)
      else
        raise "unknown event #{t}"
      end
      draw_now
    end
  end

  # leave the tool when the run ends, as SketchUp does when another tool is picked
  def self.end_tool
    return unless @tool
    t = @tool
    @tool = nil
    t.deactivate(view) if t.respond_to?(:deactivate)
  end

  # ---- Follow Me and textures --------------------------------------------

  # the points of a path given as edges / a curve / points, in order
  def self.path_points(path)
    list = path.flatten.compact
    return list.map { |p| SC.pt(p) } if list.all? { |p| p.is_a?(Array) || p.is_a?(Geom::Point3d) }
    edges = list.flat_map { |e| e.respond_to?(:edges) && !e.is_a?(Sketchup::Edge) ? e.edges : [e] }
    raise ArgumentError, "Follow Me needs a path of edges or points" unless edges.all? { |e| e.is_a?(Sketchup::Edge) }
    pts = [SC.pt(edges[0].start.position)]
    edges.each do |e|
      a = SC.pt(e.start.position)
      b = SC.pt(e.end.position)
      last = pts.last
      d = ->(p, q) { (p[0] - q[0])**2 + (p[1] - q[1])**2 + (p[2] - q[2])**2 }
      if d.(last, a) < 1e-6 then pts << b
      elsif d.(last, b) < 1e-6 then pts << a
      else
        # edges in the wrong order or direction: chain from whichever end meets
        pts = [b, a] + pts if d.(pts.first, a) < 1e-6 || d.(pts.first, b) < 1e-6
        pts << b if pts.last != b && pts.last == last
      end
    end
    pts
  end
end

module Geom
  class Point3d
    attr_writer :x, :y, :z
    def set!(*a); p = Point3d.new(*a); @x, @y, @z = p.x, p.y, p.z; self; end
    def transform!(t); p = t * self; @x, @y, @z = p.x, p.y, p.z; self; end
    def distance_to_plane(pl); (pl[0] * @x + pl[1] * @y + pl[2] * @z + pl[3]).abs; end
    def on_plane?(pl); distance_to_plane(pl) < 1e-6; end
    def clone; Point3d.new(@x, @y, @z); end
    alias dup clone
  end

  class Vector3d
    attr_writer :x, :y, :z
    def transform!(t); v = t.apply_vector(self); @x, @y, @z = v.x, v.y, v.z; self; end
    def set!(*a); v = Vector3d.new(*a); @x, @y, @z = v.x, v.y, v.z; self; end
    def clone; Vector3d.new(@x, @y, @z); end
    alias dup clone
    def *(k); k.is_a?(Numeric) ? scale(k) : dot(k); end
    def axes
      z = normalize
      x = (z.parallel?(Vector3d.new(0, 0, 1)) ? Vector3d.new(1, 0, 0) : Vector3d.new(0, 0, 1).cross(z)).normalize
      [x, z.cross(x).normalize, z]
    end
  end

  def self.intersect_line_plane(line, plane)
    pt, v = line
    pt = Point3d.new(pt)
    v = Vector3d.new(v.respond_to?(:to_a) ? v.to_a : v)
    if plane.length == 2
      ppt = Point3d.new(plane[0])
      n = Vector3d.new(plane[1])
      d = -(n.x * ppt.x + n.y * ppt.y + n.z * ppt.z)
    else
      n = Vector3d.new(plane[0], plane[1], plane[2])
      d = plane[3]
    end
    den = n.dot(v)
    return nil if den.abs < 1e-12
    t = -(n.x * pt.x + n.y * pt.y + n.z * pt.z + d) / den
    Point3d.new(pt.x + v.x * t, pt.y + v.y * t, pt.z + v.z * t)
  end

  def self.point_in_polygon_2D(pt, poly, check_border = true)
    x, y = pt[0], pt[1]
    inside = false
    j = poly.length - 1
    poly.each_with_index do |p, i|
      q = poly[j]
      if (p[1] > y) != (q[1] > y) && x < (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]).to_f + p[0]
        inside = !inside
      end
      j = i
    end
    inside
  end
end

module Sketchup
  # ---- the model as it was: edges, vertices, faces know each other ----------

  class Vertex
    def edges; (@edges ||= []); end
    def faces; edges.flat_map(&:faces).uniq; end
    def link_edge(e); (@edges ||= []) << e unless (@edges ||= []).include?(e); end
  end

  class Edge
    def add_face(f); (@faces ||= []) << f unless (@faces ||= []).include?(f); end
    def start; @verts ? @verts[0] : Vertex.new(@points[0]); end
    def end; @verts ? @verts[1] : Vertex.new(@points[1]); end
    def all_connected; Sketchup.connected_to(self); end
    def other_vertex(v); v == start ? self.end : start; end
    def used_by?(f); faces.include?(f); end
    def soft?; !!@soft; end
    def smooth?; !!@smooth; end
    def curve; nil; end
    def common_face(o); (faces & o.faces).first; end
    def reversed_in?(f); false; end
    def typename; "Edge"; end
  end

  class Face
    def outer_loop; loops[0]; end
    def typename; "Face"; end
    def all_connected; Sketchup.connected_to(self); end
    # sweep this face along a path of edges / a curve / points (Follow Me)
    def followme(*path)
      pts = SC.path_points(path)
      raise ArgumentError, "Follow Me needs a path of at least two points" if pts.length < 2
      SC.emit({ cmd: "follow_me", face: jid, points: pts.map { |p| SC.m(p) } })
      true
    end
  end

  class LoopOf
    attr_reader :face, :edges, :vertices
    def initialize(face, edges, vertices); @face = face; @edges = edges; @vertices = vertices; end
    def edgeuses; @edges; end
  end

  # everything joined to `start` by shared edges: faces, edges and vertices
  def self.connected_to(start)
    seen = {}
    out = []
    queue = [start]
    until queue.empty?
      e = queue.shift
      next if seen[e.object_id]
      seen[e.object_id] = true
      out << e
      case e
      when Face then queue.concat(e.edges).concat(e.vertices)
      when Edge then queue.concat(e.faces).concat([e.start, e.end])
      when Vertex then queue.concat(e.edges)
      end
    end
    out
  end

  # entity classes scripts test for (is_a?, grep); the model only has some of them
  %w[Image Text Dimension DimensionLinear DimensionRadial ConstructionPoint ConstructionLine SectionPlane Axes
     Curve ArcCurve Page Behavior Classifications].each do |n|
    const_set(n, Class.new(n == "Image" || n == "Text" || n.start_with?("Dim") || n.start_with?("Constr") || n == "SectionPlane" ? Drawingelement : Entity)) unless const_defined?(n)
  end

  class Group
    def transformation; Geom::Transformation.new; end
    def instances; [self]; end
    def typename; "Group"; end
  end
  class Selected
    def real_id; @ref_id; end
    def vertices; []; end
    def edges; []; end
  end

  # ---- textures ----------------------------------------------------------------

  class Texture
    attr_reader :filename, :data
    attr_accessor :width, :height
    def initialize(data, w, h); @data = data; @filename = data.start_with?("data:") ? "texture.png" : data; @width = w; @height = h; end
    def image_width; 128; end
    def image_height; 128; end
    def size=(s); @width = s.to_f; @height = s.to_f; end
    def valid?; true; end
  end

  class Material
    def texture; @texture; end
    # a texture is an image the script can't read (no files): pass a data: URL,
    # or [data_url, width, height] (inches, as in SketchUp)
    def texture=(src)
      return (@texture = nil) if src.nil?
      src, w, h = src if src.is_a?(Array)
      raise ArgumentError, "Material#texture= needs an image as a data: URL (a script can't read files in SketchCraft)" unless src.is_a?(String) && src.start_with?("data:")
      @texture = Texture.new(src, (w || 12.0).to_f, (h || w || 12.0).to_f)
      SC.emit({ cmd: "texture", name: @name, data: src, width: @texture.width * SC::M_PER_IN, height: @texture.height * SC::M_PER_IN })
    end
    def use_alpha?; false; end
  end

  # ---- selection (changes tell its observers) ---------------------------------

  class Selection
    def observers; @observers ||= []; end
    def add_observer(o); observers << o; true; end
    def remove_observer(o); observers.delete(o); true; end
    def replace_silently(items); @items = items.dup; end
    def replace(items)
      return if items.map { |i| i.entityID } == @items.map { |i| i.entityID }
      @items = items.dup
      SC.notify(observers, :onSelectionBulkChange, self)
    end
    def clear
      return self if @items.empty?
      @items = []
      SC.notify(observers, :onSelectionCleared, self)
      SC.notify(observers, :onSelectionBulkChange, self)
      self
    end
    def add(*ents)
      ents.flatten.each { |e| @items << e unless contains?(e) }
      SC.notify(observers, :onSelectionBulkChange, self)
      @items.length
    end
    def remove(*ents)
      ents.flatten.each { |e| @items.delete_if { |i| i.equal?(e) || i.entityID == e.entityID } }
      SC.notify(observers, :onSelectionBulkChange, self)
    end
    def toggle(*ents); ents.flatten.each { |e| contains?(e) ? @items.delete(e) : @items << e }; SC.notify(observers, :onSelectionBulkChange, self); end
    def contains?(e); @items.any? { |i| i.equal?(e) || i.entityID == e.entityID }; end
    alias include? contains?
    def model; Sketchup.active_model; end
    def single_object?; @items.length == 1; end
    def grep(k, &b); @items.grep(k, &b); end
    def last; @items.last; end
  end

  # ---- observers -------------------------------------------------------------

  %w[SelectionObserver EntitiesObserver ModelObserver EntityObserver InstanceObserver ToolsObserver
     AppObserver MaterialsObserver LayersObserver DefinitionsObserver DefinitionObserver ViewObserver
     FrameChangeObserver PagesObserver RenderingOptionsObserver ShadowInfoObserver OptionsProviderObserver
     ComponentObserver].each { |n| const_set(n, Class.new) unless const_defined?(n) }

  class Entity
    # the model is read again after a change, so the same face can be two objects: they are the same entity
    def ==(o); equal?(o) || (!real_id.nil? && o.is_a?(Entity) && o.real_id == real_id); end
    def eql?(o); self == o; end
    def hash; real_id.nil? ? super : real_id.hash; end
    def observers; @observers ||= []; end
    def add_observer(o); observers << o; true; end
    def remove_observer(o); observers.delete(o); true; end
  end

  class Entities
    def observers; @observers ||= []; end
    def add_observer(o); observers << o; true; end
    def remove_observer(o); observers.delete(o); true; end
    alias keep_without_observers keep
    def keep(e)
      keep_without_observers(e)
      SC.notify(observers, :onElementAdded, self, e)
      e
    end
    def grep(k, &b); to_a.grep(k, &b); end
    def add_faces_from_mesh(*_); SC.unsupported("Entities#add_faces_from_mesh"); end
  end

  class Model
    def observers; @observers ||= []; end
    def add_observer(o); observers << o; true; end
    def remove_observer(o); observers.delete(o); true; end
    def tools; @tools ||= Tools.new; end
    def active_view; SC.view; end
    def select_tool(t)
      SC.end_tool
      SC.tool = t
      t.activate if t && t.respond_to?(:activate)
      SC.notify(tools.observers, :onActiveToolChanged, tools, t.class.name, 0) if t
      true
    end
    alias start_operation_plain start_operation
    def start_operation(*a); SC.notify(observers, :onTransactionStart, self); true; end
    def commit_operation; SC.notify(observers, :onTransactionCommit, self); true; end
    def definition_list; definitions; end
    # kept in the model file, for this plugin (see SC.saved)
    def get_attribute(d, k, default = nil); (SC.saved("attrs")[d.to_s] || {}).fetch(k.to_s, default); end
    def set_attribute(d, k, v); (SC.saved("attrs")[d.to_s] ||= {})[k.to_s] = v; end
    def delete_attribute(d, k = nil); k.nil? ? SC.saved("attrs").delete(d.to_s) : (SC.saved("attrs")[d.to_s] || {}).delete(k.to_s); end
    def attribute_dictionary(n, create = false); SC.saved("attrs")[n.to_s] ||= {} if create; SC.saved("attrs")[n.to_s]; end
    def modified?; false; end
    def valid?; true; end
    def guid; "sketchcraft"; end
    def active_path; nil; end
    def edit_transform; Geom::Transformation.new; end
    def rendering_options; @rendering_options ||= {}; end
    def pages; []; end
    def selection; @selection; end
  end

  class Tools
    def observers; @observers ||= []; end
    def add_observer(o); observers << o; true; end
    def remove_observer(o); observers.delete(o); true; end
    def push_tool(t); @stack = (@stack || []) << SC.tool; Sketchup.active_model.select_tool(t); end
    def pop_tool; Sketchup.active_model.select_tool((@stack || []).pop); end
    def active_tool_id; 0; end
  end

  def self.add_observer(o); (@app_observers ||= []) << o; true; end
  def self.remove_observer(o); (@app_observers ||= []).delete(o); true; end
  def self.active_model_selection; active_model.selection; end
  def self.read_default(section, key, default = nil); SC.defaults.fetch("#{section}/#{key}", default); end
  def self.write_default(section, key, value); SC.defaults["#{section}/#{key}"] = value; end
  def self.is_64bit?; true; end
  def self.get_locale; "en-US"; end
  def self.app_name; "SketchUp"; end
  def self.status_text=(t); SC.status = t; end
  def self.set_status_text(t, *_); SC.status = t; end
  def self.vcb_value=(v); `globalThis.__vcb = #{v.to_s}`; end
  def self.vcb_label=(v); `globalThis.__vcb_label = #{v.to_s}`; end
  def self.undo; SC.unsupported("Sketchup.undo (undo from the Edit menu)"); end
  def self.file_new; SC.unsupported("Sketchup.file_new"); end

  # ---- the tool, the view and what it sees ---------------------------------------

  class Tool
    def activate; end
    def deactivate(view); end
    def suspend(view); end
    def resume(view); end
    def onCancel(reason, view); end
    def onReturn(view); end
    def onUserText(text, view); end
    def onKeyDown(key, repeat, flags, view); end
    def onKeyUp(key, repeat, flags, view); end
    def onLButtonDown(flags, x, y, view); end
    def onLButtonUp(flags, x, y, view); end
    def onLButtonDoubleClick(flags, x, y, view); end
    def onRButtonDown(flags, x, y, view); end
    def onRButtonUp(flags, x, y, view); end
    def onMouseMove(flags, x, y, view); end
    def onSetCursor; 0; end
    def draw(view); end
    def getExtents; Geom::BoundingBox.new; end
    def enableVCB?; false; end
    def getMenu(menu); end
    def statusText; ""; end
  end

  # the app's camera (inches), as the last event gave it
  class Camera
    attr_reader :eye, :target, :fov
    def initialize
      @eye = Geom::Point3d.new(100, -100, 100)
      @target = Geom::Point3d.new(0, 0, 0)
      @up = Geom::Vector3d.new(0, 0, 1)
      @fov = 35.0
    end
    def look(eye, target, up, fov, height); @eye = eye; @target = target; @up = up; @fov = fov; @height = height; end
    def direction; (@target - @eye).normalize; end
    # square to the direction, as SketchUp's
    def up; xaxis.cross(direction).normalize; end
    def perspective?; @height.nil?; end
    # how tall the view is in the model, for a parallel view
    def height; @height; end
    def zaxis; direction; end
    def xaxis
      x = direction.cross(@up)
      x.length < 1e-9 ? Geom::Vector3d.new(1, 0, 0) : x.normalize
    end
    def yaxis; up; end
  end

  class InputPoint
    attr_reader :position
    def initialize(*a); @position = a[0].is_a?(Geom::Point3d) ? a[0] : nil; @valid = !@position.nil?; end
    def pick(view, x, y, ref = nil)
      @position = view.point
      @face = view.pick_ids.map { |i| SC.entity_by_id(i) }.find { |e| e.is_a?(Face) }
      @valid = !@position.nil?
      @valid
    end
    def valid?; @valid; end
    def clear; @position = nil; @valid = false; @face = nil; end
    def copy!(o); @position = o.position; @valid = o.valid?; @face = o.face; self; end
    def face; @face; end
    def edge; nil; end
    def vertex; nil; end
    def instance_path; nil; end
    def degrees_of_freedom; 3; end
    def display?; false; end
    def tooltip; ""; end
    def transformation; Geom::Transformation.new; end
    def draw(view); end
    def ==(o); o.is_a?(InputPoint) && position == o.position; end
  end

  # what is under the cursor comes with the event (`pick`: ids, front first); the host does the picking
  class PickHelper
    def initialize; @picked = []; end
    def do_pick(x = nil, y = nil, *_)
      @picked = SC.view.pick_ids.map { |i| SC.entity_by_id(i) }.compact
      @picked.length
    end
    def count; @picked.length; end
    def all_picked; @picked.dup; end
    def best_picked; @picked.first; end
    def picked_face; @picked.find { |e| e.is_a?(Face) }; end
    def picked_edge; @picked.find { |e| e.is_a?(Edge) }; end
    def picked_element; @picked.first; end
    def leaf_at(i); @picked[i]; end
    def element_at(i); @picked[i]; end
    def depth_at(i); 1; end
    def path_at(i); [@picked[i]]; end
    def transformation_at(i); Geom::Transformation.new; end
    def init(*_); true; end
    def pick_segment(*_); false; end
  end

  class View
    attr_accessor :point, :cursor, :pick_ids
    attr_reader :vpwidth, :vpheight, :camera
    MAX_LINES = 5000
    def initialize
      @point = nil
      @cursor = [0, 0]
      @pick_ids = []
      @camera = Camera.new
      @vpwidth = 1280
      @vpheight = 800
      @color = nil
    end

    # the camera and the size of the view, from the app (metres)
    def look(v)
      at = ->(p) { [`#{p}[0]` / SC::M_PER_IN, `#{p}[1]` / SC::M_PER_IN, `#{p}[2]` / SC::M_PER_IN] }
      tall = `#{v}.height == null ? nil : #{v}.height`
      @camera.look(Geom::Point3d.new(*at.(`#{v}.eye`)), Geom::Point3d.new(*at.(`#{v}.target`)), Geom::Vector3d.new(`#{v}.up[0]`, `#{v}.up[1]`, `#{v}.up[2]`), `#{v}.fov`, tall.nil? ? nil : tall / SC::M_PER_IN)
      @vpwidth = `#{v}.w`
      @vpheight = `#{v}.h`
    end

    # ---- drawing: what a tool draws is shown as lines (a filled shape, as its outline); text is not shown

    def drawing_color=(c)
      @color = begin
        k = c.is_a?(Color) ? c : Color.new(c)
        "#" + [k.red, k.green, k.blue].map { |n| n.to_i.clamp(0, 255).to_s(16).rjust(2, "0") }.join
      rescue StandardError
        nil
      end
    end
    def line_width=(w); w; end
    def line_stipple=(s); s; end
    # by its direction, as SketchUp's: red, green and blue along the axes
    def set_color_from_line(a, b)
      d = SC.vec(b) - SC.vec(a)
      self.drawing_color = if d.length < 1e-9 then "black"
                           elsif d.parallel?(Geom::Vector3d.new(1, 0, 0)) then [224, 57, 62]
                           elsif d.parallel?(Geom::Vector3d.new(0, 1, 0)) then [46, 157, 91]
                           elsif d.parallel?(Geom::Vector3d.new(0, 0, 1)) then [31, 111, 235]
                           else "black"
                           end
    end

    def seg(a, b)
      return if `globalThis.__draw.length` >= MAX_LINES
      p = SC.m(a)
      q = SC.m(b)
      `globalThis.__draw.push({from: #{p}, to: #{q}, color: #{@color.nil? ? `undefined` : @color}})`
      nil
    end

    def points_in(args)
      args = args.reject { |a| a.is_a?(Hash) }
      args = args[0] if args.length == 1 && args[0].is_a?(Array) && !args[0][0].is_a?(Numeric)
      args
    end

    def ring(pts); pts.each_with_index { |p, i| seg(p, pts[(i + 1) % pts.length]) } if pts.length > 1; end

    def draw(mode, *args)
      pts = points_in(args)
      case mode
      when 0 then draw_points(pts)
      when 1 then pts.each_slice(2) { |a, b| seg(a, b) if b }
      when 2, 9 then ring(pts)
      when 3 then pts.each_cons(2) { |a, b| seg(a, b) }
      when 4 then pts.each_slice(3) { |t| ring(t) if t.length == 3 }
      when 5 then pts.each_cons(3) { |t| ring(t) }
      when 6 then (1...pts.length - 1).each { |i| ring([pts[0], pts[i], pts[i + 1]]) }
      when 7 then pts.each_slice(4) { |t| ring(t) if t.length == 4 }
      when 8 then (0..pts.length - 4).step(2) { |i| ring([pts[i], pts[i + 1], pts[i + 3], pts[i + 2]]) } if pts.length > 3
      end
      self
    end
    def draw_line(*args); draw(1, *args); end
    def draw_lines(*args); draw(1, *args); end
    def draw_polyline(*args); draw(3, *args); end
    # a small cross at each point, `size` pixels across
    def draw_points(pts, size = 6, _style = 1, color = nil)
      self.drawing_color = color if color
      pts = [pts] unless pts.is_a?(Array) && !pts[0].is_a?(Numeric)
      pts.each do |p|
        q = Geom::Point3d.new(*SC.pt(p))
        r = pixels_to_model(size / 2.0, q)
        x = camera.xaxis.scale(r)
        y = camera.yaxis.scale(r)
        seg(q - x, q + x)
        seg(q - y, q + y)
      end
      self
    end
    # in pixels on the screen: on the plane through what the camera looks at, so it shows where it should
    def draw2d(mode, *args); draw(mode, points_in(args).map { |p| on_screen(SC.pt(p)) }); end
    def draw_text(*_); self; end

    # ---- the model and the screen

    # pixels per inch, for something `z` inches ahead of the camera
    def scale_at(z)
      return @vpheight / camera.height if camera.height
      (@vpheight / 2.0) / Math.tan(camera.fov * Math::PI / 360.0) / [z, 1e-6].max
    end
    def ahead(pt); (Geom::Point3d.new(*SC.pt(pt)) - camera.eye).dot(camera.direction); end
    def on_screen(p)
      z = camera.eye.distance(camera.target)
      k = scale_at(z)
      camera.eye + camera.direction.scale(z) + camera.xaxis.scale((p[0] - @vpwidth / 2.0) / k) + camera.yaxis.scale((@vpheight / 2.0 - p[1]) / k)
    end
    def screen_coords(pt)
      d = Geom::Point3d.new(*SC.pt(pt)) - camera.eye
      k = scale_at(d.dot(camera.direction))
      Geom::Point3d.new(@vpwidth / 2.0 + d.dot(camera.xaxis) * k, @vpheight / 2.0 - d.dot(camera.yaxis) * k, 0)
    end
    def pickray(x = nil, y = nil)
      x, y = x if x.is_a?(Array)
      far = on_screen([x || @cursor[0], y || @cursor[1]])
      return [far - camera.direction.scale(camera.eye.distance(camera.target)), camera.direction] if camera.height
      [camera.eye, (far - camera.eye).normalize]
    end
    def pixels_to_model(px, pt); px / scale_at(ahead(pt)); end

    def invalidate; self; end
    def refresh; self; end
    def model; Sketchup.active_model; end
    def inputpoint(x = nil, y = nil, *_); InputPoint.new(@point); end
    def pick_helper(*_); PickHelper.new; end
    def guess_target_view; self; end
    def tooltip=(t); `globalThis.__tooltip = #{t.to_s}`; end
    def lock_inference(*_); end
    def zoom_extents; self; end
    def center; self; end
    def text_bounds(*_); Geom::BoundingBox.new; end
    def remember_camera; self; end
    def add_observer(o); (@observers ||= []) << o; true; end
    def remove_observer(o); (@observers ||= []).delete(o); true; end
    def method_missing(name, *_); SC.unsupported("View##{name}"); end
    def respond_to_missing?(*_); false; end
  end
end

GL_POINTS = 0
GL_LINES = 1
GL_LINE_LOOP = 2
GL_LINE_STRIP = 3
GL_TRIANGLES = 4
GL_TRIANGLE_STRIP = 5
GL_TRIANGLE_FAN = 6
GL_QUADS = 7
GL_QUAD_STRIP = 8
GL_POLYGON = 9
VK_SHIFT = 16
VK_CONTROL = 17
VK_ALT = 18
VK_MENU = 18
VK_COMMAND = 91
VK_LEFT = 37
VK_UP = 38
VK_RIGHT = 39
VK_DOWN = 40
VK_DELETE = 46
VK_RETURN = 13
VK_ESCAPE = 27
VK_SPACE = 32
VK_TAB = 9
VK_BACK = 8
CONSTRAIN_MODIFIER_KEY = VK_SHIFT
CONSTRAIN_MODIFIER_MASK = 4
COPY_MODIFIER_KEY = VK_CONTROL
COPY_MODIFIER_MASK = 8
ALT_MODIFIER_KEY = VK_ALT
ALT_MODIFIER_MASK = 32
MK_LBUTTON = 1
MK_RBUTTON = 2
MK_SHIFT = 4
MK_CONTROL = 8
MK_ALT = 32
IDCANCEL = 2

# ---- dialogs and timers ----------------------------------------------------------

module UI
  class HtmlDialog
    attr_reader :id, :title
    def initialize(props = {})
      props = {} unless props.is_a?(Hash)
      @title = (props[:dialog_title] || props[:title] || "").to_s
      @callbacks = {}
      @scripts = []
      @html = ""
      @visible = false
      @id = SC.dialogs.length
      SC.dialogs << self
    end
    def set_html(html); @html = html.to_s; end
    def set_url(url); @html = ""; @url = url.to_s; end
    def set_file(path); @html = ""; @file = path.to_s; end
    def add_action_callback(name, &blk); @callbacks[name.to_s] = blk; end
    def execute_script(js); @scripts << js.to_s; end
    def show; @visible = true; self; end
    def show_modal; show; end
    def close; @visible = false; @closed.call if @closed; end
    def visible?; @visible; end
    def bring_to_front; self; end
    def center; self; end
    def set_size(w, h); @size = [w, h]; end
    def set_position(x, y); end
    def set_on_closed(&b); @closed = b; end
    alias set_on_close set_on_closed
    def set_file_or_html(*_); end
    def get_element_value(*_); ""; end
    def show_modal_and_wait; show; end
    def set_can_close(&b); end
    def set_background_color(c); end
    def set_minimum_size(*_); end
    def set_maximum_size(*_); end
    def write_image(*_); SC.unsupported("HtmlDialog#write_image"); end
    # window settings (min_width=, max_height=, navigation_buttons_enabled=…) don't matter here
    def method_missing(name, *a)
      return a[0] if name.to_s.end_with?("=")
      SC.unsupported("#{self.class.name.split('::').last}##{name}")
    end
    def respond_to_missing?(name, *_); name.to_s.end_with?("="); end
    def call_back(name, params)
      cb = @callbacks[name]
      raise "the dialog has no action callback named #{name}" unless cb
      cb.call(self, params)
    end
    def to_h; { id: @id, title: @title, html: @html, file: @file, url: @url, scripts: @scripts, visible: @visible }; end
  end

  class WebDialog < HtmlDialog
    # WebDialog.new(title, scrollable, key, w, h, resizable) or WebDialog.new(a hash of the same)
    def initialize(title = "", scrollable = true, pref_key = nil, w = 400, h = 400, *_)
      super(title.is_a?(Hash) ? { dialog_title: title[:dialog_title] || title["dialog_title"] } : { dialog_title: title })
    end
    def self.get_default_dialog_color; "#ffffff"; end
    def navigation_buttons_enabled=(v); end
  end

  class Timer
    def initialize(sec, repeat, blk); @sec = sec; @repeat = repeat; @blk = blk; @id = nil; end
    attr_accessor :id
    def fire
      @blk.call(@id)
      SC.timers.delete(@id) unless @repeat
    end
  end

  def self.start_timer(seconds, repeat = false, &blk)
    @timer_id = (@timer_id || 0) + 1
    t = Timer.new(seconds, repeat, blk)
    t.id = @timer_id
    SC.timers[@timer_id] = t
    @timer_id
  end

  def self.stop_timer(id); SC.timers.delete(id); end

  class Command
    attr_accessor :tooltip, :status_bar_text, :small_icon, :large_icon, :menu_text
    def set_validation_proc(&b); @validation = b; end
    def self.method_missing(name, *_); SC.unsupported("UI::Command.#{name}"); end
  end

  def self.toolbar(name); Toolbar.new(name); end
  def self.create_cursor(*_); 1; end
  def self.set_cursor(*_); end
  def self.refresh_inspectors; end
  def self.show_inspector(*_); end
end

# what the app shows of the run besides the journal
module SC
  def self.report
    `globalThis.__dialogs = #{SC.js(dialogs.map(&:to_h))}`
  end
end

# ---- the bits of Ruby's library that extensions lean on (no files, no network) -----------------

module JSON
  class ParserError < StandardError; end
  class GeneratorError < StandardError; end

  def self.from_js(v)
    if `#{v} === null` then nil
    elsif `Array.isArray(#{v})` then `#{v}`.map { |x| from_js(x) }
    elsif `typeof #{v} === "object"`
      h = {}
      keys = `Object.keys(#{v})`
      keys.each { |k| h[k] = from_js(`#{v}[#{k}]`) }
      h
    else v
    end
  end

  def self.parse(src, opts = {})
    r = begin
      `JSON.parse(#{src.to_s})`
    rescue Exception
      raise ParserError, "unexpected token in JSON"
    end
    h = from_js(r)
    opts[:symbolize_names] ? sym(h) : h
  end

  def self.sym(v)
    return v.map { |x| sym(x) } if v.is_a?(Array)
    return v unless v.is_a?(Hash)
    h = {}
    v.each { |k, x| h[k.to_sym] = sym(x) }
    h
  end

  # objects of your own classes answer to_json themselves (as with Ruby's json)
  def self.gen(v)
    case v
    when nil then "null"
    when true then "true"
    when false then "false"
    when Numeric then v.to_s
    when String, Symbol then `JSON.stringify(#{v.to_s})`
    when Hash then "{" + v.map { |k, x| gen(k.to_s) + ":" + gen(x) }.join(",") + "}"
    when Array then "[" + v.map { |x| gen(x) }.join(",") + "]"
    else v.to_json
    end
  end

  def self.generate(obj, *_); gen(obj); end
  def self.pretty_generate(obj, *_); `JSON.stringify(JSON.parse(#{gen(obj)}), null, 2)`; end
  def self.dump(obj, *_); generate(obj); end
end

class Object
  def to_json(*_); JSON.gen(to_s); end
end
class Hash; def to_json(*_); JSON.gen(self); end; end
class Array; def to_json(*_); JSON.gen(self); end; end
class String; def to_json(*_); JSON.gen(self); end; end
class Numeric; def to_json(*_); to_s; end; end
class NilClass; def to_json(*_); "null"; end; end
class TrueClass; def to_json(*_); "true"; end; end
class FalseClass; def to_json(*_); "false"; end; end

module Net
  class HTTP
    def self.method_missing(name, *_); SC.unsupported("Net::HTTP (extensions run without a network)"); end
    def initialize(*_); SC.unsupported("Net::HTTP (extensions run without a network)"); end
  end
  HTTPS = HTTP
end

module Win32; end

ENV["TMPDIR"] ||= "/tmp" if defined?(ENV)

# the parts of Set that Opal's lacks
class Set
  def &(o); self.class.new(to_a.select { |x| o.include?(x) }); end unless method_defined?(:&)
  def |(o); self.class.new(to_a + o.to_a); end unless method_defined?(:|)
  def -(o); self.class.new(to_a.reject { |x| o.include?(x) }); end unless method_defined?(:-)
  def intersection(o); self & o; end unless method_defined?(:intersection)
  def union(o); self | o; end unless method_defined?(:union)
  def difference(o); self - o; end unless method_defined?(:difference)
  def disjoint?(o); (self & o).empty?; end unless method_defined?(:disjoint?)
  def intersect?(o); !(self & o).empty?; end unless method_defined?(:intersect?)
end

# SketchUp's Ruby console: what is written to it is shown with the run's output
class SCConsole
  def show; self; end
  def hide; self; end
  def visible?; false; end
  def clear; self; end
  def write(*a); $stdout.write(*a); end
  def puts(*a); $stdout.puts(*a); end
  def print(*a); $stdout.write(*a); end
  def <<(s); $stdout.write(s); self; end
  def sync=(_); end
  def flush; self; end
end
SKETCHUP_CONSOLE = SCConsole.new

# The only files a script can see are its own Ruby files, by name; nothing on the disk.
module SC
  def self.files; `Object.keys(Opal.modules)`.map { |m| "/#{m.sub(/\A\/+/, '')}.rb" }; end
  def self.plain_path(path); "/" + path.to_s.sub(/\A(\.?\/)+/, ""); end
end

class Dir
  def self.glob(pattern, *_)
    list = pattern.is_a?(Array) ? pattern : [pattern]
    list.flat_map do |pat|
      re = SC.plain_path(pat).gsub(/\{([^}]*)\}|\*\*\/|\*|\?|[.+^$()|\[\]\\]/) do |t|
        if t.start_with?("{") then "(?:#{t[1..-2].split(',').join('|')})"
        elsif t == "**/" then "(?:.*/)?"
        elsif t == "*" then "[^/]*"
        elsif t == "?" then "[^/]"
        else "\\" + t
        end
      end
      r = Regexp.new("^" + re + "$", Regexp::IGNORECASE)
      SC.files.select { |f| f =~ r }
    end.sort
  end
  def self.[](*pats); glob(pats); end
  def self.exist?(path); File.directory?(path); end
  def self.entries(path); (glob(File.join(path, "*")).map { |f| File.basename(f) }); end
end

class File
  class << self
    def file?(path); p = SC.plain_path(path).downcase; SC.files.any? { |f| f.downcase == p }; end
    def directory?(path); p = SC.plain_path(path).downcase.chomp("/") + "/"; SC.files.any? { |f| f.downcase.start_with?(p) }; end
    def exist?(path); file?(path) || directory?(path); end
    alias readable? exist?
    def writable?(_); false; end
    def read(path, *_); SC.unsupported("File.read (#{File.basename(path.to_s)}: a script can't read files)"); end
    def open(path, *_); SC.unsupported("File.open (#{File.basename(path.to_s)}: a script can't open files)"); end
    alias write open
    alias readlines read
    alias delete open
  end
end
