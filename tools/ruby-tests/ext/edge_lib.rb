# A library other extensions load from, as TT_Lib2 is: it adds no menu of its own. (A test fixture.)
module EdgeLib
  VERSION = "1.0"

  # an edge between two faces that lie flat together
  def self.between_flat_faces?(edge)
    return false unless edge.faces.length == 2
    a, b = edge.faces
    a.normal.samedirection?(b.normal) && edge.vertices.all? { |v| v.position.on_plane?(b.plane) }
  end

  # every group's entities, and the model's own
  def self.each_entities(model)
    yield model.entities
    model.definitions.each { |d| yield d.entities if d.group? }
  end
end
