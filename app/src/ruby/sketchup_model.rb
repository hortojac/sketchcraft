# The model that is already there, as a script changes it: edges, faces and corners that know each other, erased and
# merged by the same rules as SketchCraft's engine (Model::delete_with, Model::heal and Model::dissolve), so the
# script's copy stays what the model will be when its commands are replayed. Groups have definitions, and there are
# tags and materials to read. On top of sketchup.rb and sketchup_tools.rb.

module SC
  # the model as the host sent it: { faces, edges, groups, materials, tags } (see modelForRuby in ruby.ts), in metres
  def self.seed_model(model)
    snap = `globalThis.__model`
    return if `#{snap} == null`
    @snapshot_faces = {}
    @snapshot_edges = {}
    @snapshot_groups = {}
    model.entities.forget
    (`#{snap}.materials || []`).each { |n| model.materials.known(n) }
    (`#{snap}.tags || []`).each { |t| model.layers.known(`#{t}.name`, `#{t}.visible !== false`) }
    list = `#{snap}.groups || []`
    list.each do |g|
      id = `#{g}.id`
      x = Sketchup::Selected.new(id, `#{g}.name || ""`, `#{g}.kind || "group"`)
      x.seeded(`!!#{g}.hidden`, `!!#{g}.locked`, `#{g}.tag == null ? nil : #{g}.tag`)
      @snapshot_groups[id] = x
    end
    list.each do |g|
      up = @snapshot_groups[`#{g}.parent == null ? -1 : #{g}.parent`]
      (up ? up.entities : model.entities).put(@snapshot_groups[`#{g}.id`])
    end
    home = lambda do |gid|
      g = @snapshot_groups[gid]
      g ? g.entities : model.entities
    end
    at = ->(p) { Geom::Point3d.new(`#{p}[0]` / M_PER_IN, `#{p}[1]` / M_PER_IN, `#{p}[2]` / M_PER_IN) }
    (`#{snap}.edges || []`).each do |e|
      ents = home.(`#{e}.group == null ? -1 : #{e}.group`)
      a = ents.vertex(at.(`#{e}.from`), `#{e}.a`)
      b = ents.vertex(at.(`#{e}.to`), `#{e}.b`)
      x = Sketchup::Edge.new(`#{e}.id`, a.position, b.position)
      x.seeded(`!!#{e}.soft`, `!!#{e}.hidden`)
      x.link(a, b)
      @snapshot_edges[`#{e}.id`] = x
      ents.put(x)
    end
    (`#{snap}.faces || []`).each do |f|
      outer = (`#{f}.outer || []`).map { |p| at.(p) }
      next if outer.length < 3
      ents = home.(`#{f}.group == null ? -1 : #{f}.group`)
      n = `#{f}.normal`
      face = Sketchup::Face.new(`#{f}.id`, outer, Geom::Vector3d.new(`#{n}[0]`, `#{n}[1]`, `#{n}[2]`))
      name = `#{f}.material == null ? nil : #{f}.material`
      face.seeded(`!!#{f}.hidden`, name && model.materials.known(name))
      rings = [outer] + (`#{f}.inner || []`).map { |h| h.map { |p| at.(p) } }
      ids = `#{f}.corners || []`
      face.bound(rings.each_with_index.map { |r, i| r.each_with_index.map { |p, k| ents.vertex(p, (ids[i] || [])[k]) } }, ents)
      @snapshot_faces[`#{f}.id`] = face
      ents.put(face)
    end
    items = (`globalThis.__selection || []`).map do |s|
      id = `#{s}.id`
      entity_by_id(id) || Sketchup::Selected.new(id, `#{s}.name || ""`, `#{s}.kind`)
    end
    model.selection.replace_silently(items)
  end

  def self.edges_known; !@snapshot_edges.nil? && !@snapshot_edges.empty?; end

  def self.entity_by_id(i)
    return nil unless @snapshot_faces
    @snapshot_faces[i] || @snapshot_groups[i] || @snapshot_edges[i]
  end

  # edges are gone (the journal has the command): the faces either side become one when they lie flat together, else go
  def self.edges_erased(edges)
    ends = []
    edges.each do |e|
      faces = e.faces.reject(&:deleted?)
      e.gone
      ends.concat(e.vertices)
      next if faces.length == 2 && heal(faces[0], faces[1], e)
      faces.each(&:gone)
    end
    # a corner left with two edges running straight on isn't one any more
    ids = ends.uniq.select(&:straighten).map(&:real_id)
    ids.each_slice(1000) { |some| SC.emit({ cmd: "dissolve", ids: some }) }
  end

  # Model::heal: one face of two that lie flat together, or false when they can't be
  def self.heal(a, b, edge)
    return false if a.home != b.home || a.hidden? != b.hidden? || a.normal.dot(b.normal) < 1.0 - 1e-6
    p0 = a.outer[0]
    return false if b.rings.flatten.any? { |v| (v.position - p0).dot(a.normal).abs > 4e-4 }
    sides = (a.rings + b.rings).flat_map { |r| r.each_index.map { |i| [r[i], r[(i + 1) % r.length]] } }
    key = ->(x, y) { "#{x.object_id}>#{y.object_id}" }
    all = {}
    sides.each { |x, y| all[key.(x, y)] = true }
    return false unless all[key.(*edge.vertices)] && all[key.(*edge.vertices.reverse)]
    nxt = {}
    sides.each do |x, y|
      next if all[key.(y, x)]
      return false if nxt[x.object_id]
      nxt[x.object_id] = [x, y]
    end
    loops = []
    until nxt.empty?
      start, v = nxt.delete(nxt.keys.first)
      ring = [start]
      until v.equal?(start)
        ring << v
        _, v = nxt.delete(v.object_id)
        return false if v.nil?
      end
      return false if ring.length < 3
      loops << ring
    end
    outers, holes = loops.partition { |r| Sketchup::Face.newell(r.map(&:position)).dot(a.normal) > 0 }
    return false unless outers.length == 1
    old, new = [a, b].sort_by { |f| f.real_id || Float::INFINITY }
    keep, gone = new.area > old.area * (1.0 + 1e-4) ? [new, old] : [old, new]
    gone.gone
    keep.bound([outers[0]] + holes, keep.home)
    true
  end
end

module Sketchup
  class Vertex
    attr_accessor :real_id
    def erased; @erased = true; end
    def ==(o); equal?(o) || (o.is_a?(Vertex) && !real_id.nil? && o.real_id == real_id) || (o.is_a?(Vertex) && (real_id.nil? || o.real_id.nil?) && position == o.position); end
    def eql?(o); self == o; end
    def hash; SC.key(position).hash; end
    def unlink_edge(e); (@edges ||= []).delete_if { |x| x.equal?(e) }; end
    def typename; "Vertex"; end
    def parent; edges[0] ? edges[0].parent : Sketchup.active_model; end
    def loops; faces.flat_map(&:loops).select { |l| l.vertices.include?(self) }; end
    def curve_interior?; nil; end
    def used_by?(x); edges.include?(x) || faces.include?(x); end

    # two edges running straight on through here become one, as in SketchUp when a third is erased. Only for a corner the
    # model has (it is dissolved by its id). True when it was done
    def straighten
      return false if real_id.nil? || @erased || edges.length != 2
      e, f = edges
      return false if e.equal?(f) || e.real_id.nil? || f.real_id.nil?
      x = e.other_vertex(self)
      y = f.other_vertex(self)
      return false if x.equal?(y) || (x.position - position).normalize.dot((y.position - position).normalize) > -1.0 + 1e-9
      # the engine keeps the one with the higher id
      keep, drop = e.real_id > f.real_id ? [e, f] : [f, e]
      far = drop.other_vertex(self)
      faces.each { |face| face.without(self, drop) }
      drop.gone
      keep.vertices.each { |v| v.unlink_edge(keep) }
      keep.link(*(keep.start.equal?(self) ? [far, keep.end] : [keep.start, far]))
      @erased = true
      # it may now lie on an edge that was there: one of the two stays, the one with the lower id
      twin = far.edges.find { |o| !o.equal?(keep) && o.real_id && o.vertices.any? { |v| v.equal?(keep.other_vertex(far)) } }
      if twin
        low, high = twin.real_id < keep.real_id ? [twin, keep] : [keep, twin]
        high.faces.each { |face| face.swap_side(high, low) }
        high.gone
      end
      true
    end
  end

  class Edge
    def seeded(soft, hidden); @real = true; @soft = soft; @smooth = soft; @hidden = hidden; end
    def link(a, b); @verts = [a, b]; @points = [a.position, b.position]; a.link_edge(self); b.link_edge(self); end
    def vertices; [start, self.end]; end
    def faces; (@faces ||= []).reject(&:deleted?); end
    def drop_face(f); (@faces ||= []).delete_if { |x| x.equal?(f) }; end
    def gone
      @erased = true
      (@verts || []).each { |v| v.unlink_edge(self) }
    end
    def erase!
      return if @erased
      SC.unsupported("Edge#erase! (an edge of a face the script has just made)") unless @ref
      SC.emit({ cmd: "delete", ids: [jid] })
      SC.edges_erased([self])
    end
    def soft=(v); @soft = v; SC.emit({ cmd: "soften", ids: [jid], soft: v }) if @ref; end
    # soft and smooth are one thing here
    def smooth=(v); @smooth = v; self.soft = v unless !!@soft == !!v; end
    def explode_curve; []; end
    def bounds; Geom::BoundingBox.new.add(@points); end
  end

  class Face
    attr_reader :home
    def seeded(hidden, material); @real = true; @hidden = hidden; @material = material; end
    def self.newell(pts)
      n = [0.0, 0.0, 0.0]
      pts.each_with_index do |p, i|
        q = pts[(i + 1) % pts.length]
        n[0] += (p.y - q.y) * (p.z + q.z)
        n[1] += (p.z - q.z) * (p.x + q.x)
        n[2] += (p.x - q.x) * (p.y + q.y)
      end
      Geom::Vector3d.new(*n)
    end

    # its outline and holes, as corners: the edges along them become its edges
    def bound(rings, home)
      (@sides || []).flatten.each { |e| e.drop_face(self) }
      @home = home
      @rings = rings
      @outer = rings[0].map(&:position)
      @inner = rings[1..-1].map { |r| r.map(&:position) }
      @sides = rings.map do |r|
        r.each_index.map do |i|
          v = r[i]
          w = r[(i + 1) % r.length]
          e = v.edges.find { |x| x.vertices.any? { |y| y.equal?(w) } }
          # a side without a line of its own (or a host that left the edges out): one made from the outline, without an id
          e ||= Edge.new(nil, v.position, w.position).tap do |x|
            x.link(v, w)
            home.put(x) unless SC.edges_known
          end
          e.add_face(self)
          e
        end
      end
    end
    def rings; @rings || [@outer.map { |p| Vertex.new(p) }] + (@inner || []).map { |h| h.map { |p| Vertex.new(p) } }; end
    # the corner `v` is on a straight side now, and `edge` beside it is gone
    def without(v, edge)
      @rings = @rings.map { |r| r.reject { |x| x.equal?(v) } }
      @sides = @sides.map { |s| s.reject { |x| x.equal?(edge) } }
      # a hole down to a line is none, and a face down to a line is gone
      keep = @rings.each_index.select { |i| i == 0 || @rings[i].length >= 3 }
      @rings = keep.map { |i| @rings[i] }
      @sides = keep.map { |i| @sides[i] }
      @outer = @rings[0].map(&:position)
      @inner = @rings[1..-1].map { |r| r.map(&:position) }
      gone if @outer.length < 3
    end
    def swap_side(from, to)
      @sides = @sides.map { |s| s.map { |x| x.equal?(from) ? to : x } }
      to.add_face(self)
    end
    def vertices; @rings ? @rings.flatten.uniq(&:object_id) : @outer.map { |p| Vertex.new(p) }; end
    def edges; @sides ? @sides.flatten.uniq(&:object_id) : (0...@outer.length).map { |i| Edge.new(nil, @outer[i], @outer[(i + 1) % @outer.length]) }; end
    def loops; @rings ? @rings.each_index.map { |i| LoopOf.new(self, @sides[i], @rings[i]) } : [LoopOf.new(self, edges, vertices)]; end
    def gone
      @erased = true
      (@sides || []).flatten.each { |e| e.drop_face(self) }
    end
    # a face erased leaves its edges, as in SketchUp
    def erase!
      return if @erased
      SC.emit({ cmd: "delete", ids: [jid] })
      gone
    end
    # the holes are not part of it
    def area(*_)
      a = Face.newell(@outer.map { |p| Geom::Point3d.new(p) }).length / 2.0
      (@inner || []).each { |h| a -= Face.newell(h).length / 2.0 }
      a
    end
    def back_material; @back_material; end
    def get_glued_instances; []; end
    def mesh(*_); SC.unsupported("Face#mesh"); end
    # (Sketchup::Face::PointInside, PointOnEdge, PointOutside)
    def classify_point(p)
      q = Geom::Point3d.new(p)
      return 32 if ((q - @outer[0]).dot(normal)).abs > 1e-3
      drop = normal.to_a.map(&:abs).each_with_index.max[1]
      flat = ->(x) { x.to_a.each_with_index.reject { |_, i| i == drop }.map(&:first) }
      at = flat.(q)
      in_ring = ->(r) { Geom.point_in_polygon_2D(at, r.map { |x| flat.(x) }) }
      in_ring.(@outer) && (@inner || []).none? { |h| in_ring.(h) } ? 1 : 16
    end
  end

  class LoopOf
    def outer?; @face.loops[0].vertices == @vertices; end
    def convex?; true; end
  end

  class Drawingelement
    # a thing with no tag is on Layer0
    def layer; @layer.is_a?(Layer) ? @layer : Sketchup.active_model.layers[@layer.to_s] || Sketchup.active_model.layers[0]; end
    # only groups and components carry tags in SketchCraft: a face or edge is seen when what it is in is
    def layer=(l)
      l = Sketchup.active_model.layers[l.to_s] if l.is_a?(String)
      plain = l.nil? || l.name == "Layer0" || l.name == "Untagged"
      was = @layer
      @layer = plain ? nil : l
      return if is_a?(Face) || is_a?(Edge) || (plain && was.nil?)
      SC.emit({ cmd: "tag", ids: [jid], tag: plain ? nil : l.name })
    end
    def visible=(v); self.hidden = !v; end
    def locked?; false; end
    def casts_shadows?; true; end
    def receives_shadows?; true; end
    def attribute_dictionaries; nil; end
    def home=(h); @home = h; end
    def parent; @home && @home.owner ? @home.owner.definition : Sketchup.active_model; end
  end

  class Edge
    # edges have no material in SketchCraft
    def material=(m); @material = m; end
  end

  class Entities
    # into the list, without telling observers
    def put(e)
      e.home = self if e.respond_to?(:home=)
      keep_without_observers(e)
    end
    def home_verts; @verts ||= {}; end
    def forget; @items = []; @verts = {}; end
    # the corner at `p` (one per place, within a group)
    def vertex(p, id = nil)
      return home_verts[SC.key(p)] ||= Vertex.new(p) if id.nil?
      home_verts[id] ||= Vertex.new(p).tap do |v|
        v.real_id = id
        home_verts[SC.key(p)] ||= v
      end
    end
    alias add_line_alone add_line
    # a line drawn from a corner that is there meets its edges
    def add_line(a, b)
      e = add_line_alone(a, b)
      e.home = self
      e.link(vertex(e.start.position), vertex(e.end.position)) if e.is_a?(Edge)
      e
    end
    def erase_entities(*ents)
      list = ents.flatten.reject(&:deleted?).uniq(&:object_id)
      return if list.empty?
      edges, rest = list.partition { |e| e.is_a?(Edge) && e.ref }
      # faces first: an edge between two that go needn't merge them
      SC.emit({ cmd: "delete", ids: rest.map(&:jid) }) unless rest.empty?
      rest.each { |e| e.is_a?(Face) ? e.gone : e.instance_variable_set(:@erased, true) }
      return if edges.empty?
      SC.emit({ cmd: "delete", ids: edges.map(&:jid) })
      SC.edges_erased(edges)
    end
    def find(*a, &b); to_a.find(*a, &b); end
    def empty?; to_a.empty?; end
    def include?(e); to_a.any? { |x| x.equal?(e) || x == e }; end
  end

  class Entity
    # an id the host knows: whole numbers come from it, names ("rb…") from this script
    def real_id; @real ? @ref.to_i : nil; end
    def attribute_dictionaries; nil; end
    def delete_attribute(d, k = nil); k.nil? ? attr_dict.delete(d) : (attr_dict[d] || {}).delete(k); end
  end

  # a group's contents, as SketchUp has them: a definition with one instance
  class GroupDefinition < ComponentDefinition
    def initialize(group); @of = group; end
    def entities; @of.entities; end
    def instances; [@of]; end
    def count_instances; 1; end
    def count_used_instances; 1; end
    def name; @of.name; end
    def name=(n); @of.name = n; end
    def group?; true; end
    def image?; false; end
    def behavior; @behavior ||= Behavior.new; end
    def ==(o); o.is_a?(GroupDefinition) && o.instances[0] == @of; end
    def eql?(o); self == o; end
    def hash; @of.hash; end
    def parent; Sketchup.active_model; end
    def bounds; @of.bounds; end
    def valid?; @of.valid?; end
    def deleted?; @of.deleted?; end
    def hidden?; false; end
  end

  class ComponentDefinition
    def group?; false; end
    def image?; false; end
    def count_instances; @instances.length; end
    def count_used_instances; @instances.length; end
    def name=(n); @name = n; end
    def behavior; @behavior ||= Behavior.new; end
  end

  class Behavior
    def cuts_opening?; false; end
    def is2d?; false; end
    def always_face_camera?; false; end
    def snapto; 0; end
  end

  class Group
    def definition; @group_definition ||= GroupDefinition.new(self); end
    def locked?; !!@locked; end
  end

  class Selected
    def seeded(hidden, locked, tag); @hidden = hidden; @locked = locked; @layer = tag; end
    # what isn't a group or component: an id that was selected but not sent with the model
    def definition; super; end
  end

  class Definitions
    # groups' contents are definitions too, as in SketchUp; what is inside a component already in the model isn't listed
    def to_a; @all.values + Definitions.groups_in(Sketchup.active_model.entities); end
    def self.groups_in(ents)
      ents.to_a.select { |e| e.is_a?(Group) && !e.is_a?(ComponentInstance) && !(e.is_a?(Selected) && e.typename != "Group") }.flat_map { |g| [g.definition] + groups_in(g.entities) }
    end
    def each(&b); to_a.each(&b); end
    def length; to_a.length; end
    alias size length
    alias count length
    def unique_name(n); i = 1; i += 1 while @all["#{n}##{i}"]; @all[n] ? "#{n}##{i}" : n; end
    def purge_unused; SC.emit({ cmd: "purge" }); self; end
  end

  class Material
    def alpha; @alpha || 1.0; end
    def materialType; @texture ? 1 : 0; end
    def attribute_dictionaries; nil; end
    def to_s; @name; end
  end

  class Materials
    # one the model has: nothing to record
    def known(name); @all[name] ||= Material.new(name); end
    def [](name); name.is_a?(Material) ? name : name.is_a?(Integer) ? @all.values[name] : @all[name.to_s]; end
    def current=(_); end
    def count(*a, &b); a.empty? && !b ? @all.length : to_a.count(*a, &b); end
    def include?(m); @all.value?(m); end
    def purge_unused; SC.emit({ cmd: "purge_materials" }); self; end
    def remove(m); SC.emit({ cmd: "delete_material", name: (m.is_a?(Material) ? m.name : m.to_s) }); @all.delete(m.is_a?(Material) ? m.name : m.to_s); true; end
    alias size length
  end

  class Layer
    def visible?; @visible != false; end
    def seen(v); @visible = v; self; end
    def visible=(v); @visible = v; SC.emit({ cmd: "tag_visible", tag: @name, visible: v }); end
    def display_name; @name; end
    def to_s; @name; end
  end

  class Layers
    def known(name, visible); (@all[name] ||= Layer.new(name)).seen(visible); end
    def [](name); name.is_a?(Integer) ? @all.values[name] : @all[name.to_s]; end
    # a tag in use has things on it, and an empty one does no harm: they stay
    def purge_unused; self; end
    alias size length
    def count(*a, &b); a.empty? && !b ? @all.length : to_a.count(*a, &b); end
  end

  class Styles
    include Enumerable
    def each(&b); [].each(&b); end
    def count(*_); 0; end
    def length; 0; end
    def purge_unused; self; end
  end

  class Model
    def styles; @styles ||= Styles.new; end
    def number_faces; ([entities] + definitions.map(&:entities)).sum { |e| e.grep(Face).length }; end
    def parent; nil; end
  end

  class Selection
    def valid?; true; end
  end

  def self.version_number; 24_000_000; end unless respond_to?(:version_number)
end

module Geom
  # the plane through points, as [a, b, c, d] with a unit normal
  def self.fit_plane_to_points(*pts)
    pts = pts.flatten.map { |p| Point3d.new(p.respond_to?(:position) ? p.position : p) }
    n = Sketchup::Face.newell(pts)
    # points that aren't a loop in order (two faces' corners, one after the other) can cancel out: take three that don't
    if n.length < 1e-9
      a = pts[0]
      b = pts.max_by { |p| p.distance(a) }
      c = pts.max_by { |p| (p - a).cross(b - a).length }
      n = (b - a).cross(c - a)
    end
    n = n.normalize
    c = [0, 1, 2].map { |i| pts.sum { |p| p[i] } / pts.length.to_f }
    [n.x, n.y, n.z, -(n.x * c[0] + n.y * c[1] + n.z * c[2])]
  end

  class Point3d
    alias on_plane_exact? on_plane?
    # SketchUp's tolerance: a thousandth of an inch. A plane is [a, b, c, d] or [point, normal]
    def on_plane?(pl)
      pl = (n = Vector3d.new(pl[1]).normalize) && [n.x, n.y, n.z, -n.dot(Point3d.new(pl[0]))] if pl.length == 2
      distance_to_plane(pl) < 1e-3
    end
  end
end

module Kernel
  def global_variables; []; end
end

# SketchUp's lengths are numbers of their own kind; here they are plain numbers in inches, so nothing is a Length
class Length < Numeric; end unless defined?(Length)

{ "MB_MULTILINE" => 16, "MB_ABORTRETRYIGNORE" => 2, "MB_YESNOCANCEL" => 3, "MB_RETRYCANCEL" => 5, "IDABORT" => 3, "IDRETRY" => 4, "IDIGNORE" => 5, "IDYES" => 6, "IDNO" => 7 }.each { |k, v| Object.const_set(k, v) unless Object.const_defined?(k) }
