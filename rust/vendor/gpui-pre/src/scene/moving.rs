//! ORBITERM: what moves or fades by itself, before every present, without anything drawn anew. Glyphs are clipped where they are
//! then, and as strong there as the fades they were painted under say; shadows and fills only change their strength.

use super::*;

/// Glyphs that move together, where they stand before they do.
pub struct MovingGlyphs {
    letters: Vec<MonochromeSprite>,
    pictures: Vec<PolychromeSprite>,
    way: SpriteAnimation,
    /// Where it can be seen.
    pub(super) mask: ContentMask<ScaledPixels>,
}

/// A colour glyph that moves. Its sprite has no transformation: its bounds are moved.
pub(super) struct MovingPicture {
    stands: PolychromeSprite,
    way: SpriteAnimation,
}

impl Scene {
    /// What is painted from now on is kept until `finish_moving` instead of being drawn.
    pub(crate) fn start_moving(&mut self) {
        self.gathered = Some(Vec::new());
    }

    /// Glyphs that move stand on parts of a pixel: they can't have coloured edges.
    pub(crate) fn is_gathering(&self) -> bool {
        self.gathered.is_some()
    }

    /// Draws what was gathered since `start_moving`: it goes the `way`, seen inside `mask`.
    pub(crate) fn finish_moving(&mut self, mask: ContentMask<ScaledPixels>, way: TimedTransformation, scale_factor: f32) {
        let timed = way;
        let mut way = SpriteAnimation::new(way, Point::default(), scale_factor);
        way.under = [self.fades.first().copied(), self.fades.get(1).copied()];
        let (mut letters, mut pictures) = (Vec::new(), Vec::new());
        for part in self.gathered.take().into_iter().flatten() {
            match part {
                Primitive::Shadow(shadow) => self.insert_primitive(Primitive::AnimatedShadow(Shadow { content_mask: mask, ..shadow }, Box::new(timed))),
                Primitive::Quad(fill) => self.insert_primitive(Primitive::AnimatedFill(Quad { content_mask: mask, ..fill }, Box::new(timed))),
                Primitive::MonochromeSprite(letter) => letters.push(MonochromeSprite { content_mask: mask, ..letter }),
                Primitive::PolychromeSprite(picture) => pictures.push(PolychromeSprite { content_mask: mask, ..picture }),
                other => self.insert_primitive(other),
            }
        }
        if !letters.is_empty() || !pictures.is_empty() {
            self.try_insert_primitive(Primitive::MovingGlyphs(Rc::new(MovingGlyphs { letters, pictures, way, mask })));
        }
    }

    pub(super) fn push_moving(&mut self, moving: &MovingGlyphs, order: DrawOrder) {
        let moves = moving.way.transformation.is_animated();
        for letter in &moving.letters {
            let way = SpriteAnimation { base_color: letter.color, ..moving.way };
            let mut letter = MonochromeSprite { order, ..*letter };
            if moves {
                letter.animation = SpriteAnimationId(self.animations.len() as u32);
                self.animations.push(way);
            }
            way.pose(&mut letter, Duration::ZERO);
            self.monochrome_sprites.push(letter);
        }
        for picture in &moving.pictures {
            let stands = PolychromeSprite { order, ..*picture };
            let mut picture = MovingPicture { stands, way: moving.way };
            let mut now = picture.at(Duration::ZERO);
            if moves {
                // The shaders don't read it: it finds the picture again once the sprites are sorted.
                now.pad = self.moving_pictures.len() as u32 + 1;
                picture.stands.pad = now.pad;
                self.moving_pictures.push(picture);
            }
            self.polychrome_sprites.push(now);
        }
    }

    pub(super) fn find_moving_pictures(&mut self) {
        if self.moving_pictures.is_empty() {
            return;
        }
        for (index, sprite) in self.polychrome_sprites.iter().enumerate() {
            if let Some(picture) = (sprite.pad as usize).checked_sub(1).and_then(|at| self.moving_pictures.get_mut(at)) {
                picture.way.sprite_index = index;
            }
        }
    }

    pub(super) fn advance_moving_pictures(&mut self, elapsed: Duration) {
        for picture in &self.moving_pictures {
            if let Some(sprite) = self.polychrome_sprites.get_mut(picture.way.sprite_index) {
                *sprite = picture.at(elapsed);
            }
        }
    }
}

impl MovingPicture {
    fn at(&self, elapsed: Duration) -> PolychromeSprite {
        let pose = self.way.transformation.at(elapsed);
        let mut sprite = self.stands;
        sprite.bounds.origin = sprite.bounds.origin + pose.translation().scale(self.way.scale_factor);
        sprite.opacity *= pose.alpha_factor() * self.way.strength(&sprite.bounds);
        sprite
    }
}

impl SpriteAnimation {
    /// Puts the sprite where it is at `elapsed`.
    pub(super) fn pose(&self, sprite: &mut MonochromeSprite, elapsed: Duration) {
        let pose = self.transformation.at(elapsed);
        sprite.transformation = pose.into_matrix(self.center, self.scale_factor);
        let strength = if self.under[0].is_some() {
            self.strength(&sprite.transformation.transform_bounds(sprite.bounds))
        } else {
            1.0
        };
        sprite.color = self.base_color.opacity(pose.alpha_factor() * strength);
    }

    /// What the fades leave of something here, taken at its middle.
    fn strength(&self, bounds: &Bounds<ScaledPixels>) -> f32 {
        let middle = bounds.center();
        self.under.iter().flatten().map(|fade| fade.strength_at(middle)).product()
    }
}
