// Games made using `agb` are no_std which means you don't have access to the standard
// Rust library. This is because the Game Boy Advance doesn't really have an operating
// system, so most of the content of the standard library doesn't apply.
#![no_std]
// `agb` defines its own `main` function, so you must declare your game's main function
// using the #[agb::entry] proc macro. Failing to do so will cause failure in linking
// which won't be a particularly clear error message.
#![no_main]
// This is required to allow writing tests
#![cfg_attr(test, feature(custom_test_frameworks))]
#![cfg_attr(test, reexport_test_harness_main = "test_main")]
#![cfg_attr(test, test_runner(agb::test_runner::test_runner))]

// By default, no_std crates don't get alloc, so you won't be able to use things like Vec
// until you declare the extern crate. `agb` provides an allocator so it will all work
extern crate alloc;

// The main function must take 1 argument and never returns, and must be marked with
// the #[agb::entry] macro.
#[agb::entry]
fn main(mut gba: agb::Gba) -> ! {
    game1(gba);
}

use alloc::format;
use agb::include_aseprite;
use agb::include_background_gfx;
use agb::include_wav;
use agb::sound::mixer::{SoundChannel, SoundData};
use agb::sound::mixer::Frequency;
use agb::display::object::Object;
use agb::display::object::SpriteVram;
use agb::fixnum::vec2;
use agb::rng;
use agb::display::font::{Layout, AlignmentKind, Font, RegularBackgroundTextRenderer, ChangeColour, LayoutSettings};
use agb::display::Rgb15;
use agb::input::Tri;
use serde::{Deserialize, Serialize};
use agb::save::SaveSlotManager;
use agb::save::Slot;


include_aseprite!(
            mod sprites,
            "gfx/snake_sprites.aseprite"
        );

include_background_gfx!(
    mod background,
    GRASS_LAND => deduplicate "gfx/snake_background.aseprite",
);

static BACKGROUND_MUSIC: SoundData = include_wav!("sfx/snek_gba_8bit.wav");

#[derive(Clone, Serialize, Deserialize)]
struct SaveData {
    level: u32,
    score: u32,
    inventory: [u16; 20],
}

const SAVE_MAGIC: [u8; 32] = *b"gba-snake-v2-64645c9000000000000"; //title-version-gitcommithash0+<32
static FONT: Font = agb::include_font!("fnt/SquareFont.ttf", 4);

pub fn game1(mut gba: agb::Gba) -> !
{
    //gba hardware access
    let mut gfx = gba.graphics.get();
    let mut input = agb::input::ButtonController::new();
    let mut save_manager: SaveSlotManager = gba
        .save
        .init_sram(
            1,
            SAVE_MAGIC,
        )
        .expect("Failed to initialize save");

    let mut mixer = gba.mixer.mixer(Frequency::Hz32768);
    let mut background_music = SoundChannel::new(BACKGROUND_MUSIC);
    background_music.stereo();
    background_music.should_loop();
    mixer.play_sound(background_music);

    let mut highscore = 0;

    match save_manager.slot(0) {
        Slot::Valid(_) => {
            let loaded_save_data: SaveData = save_manager.read(0).expect("Failed to load");
            highscore = loaded_save_data.score;
        }
        Slot::Empty => {
            // No save data, start a new game
        }
        Slot::Corrupted => {
            // Save data is corrupted, cannot be recovered
            // This can happen if save media is damaged or
            // if a crash occurred and recovery failed
        }
    }


    gfx.set_background_palettes(background::PALETTES);
    gfx.set_background_palette_colour(0, 6, Rgb15::WHITE);
    use agb::display::{
        Priority,
        tiled::{RegularBackground, RegularBackgroundSize, TileFormat},
    };

    let mut bg = RegularBackground::new(
        Priority::P3,
        RegularBackgroundSize::Background32x32,
        TileFormat::FourBpp
    );

    let mut bg_text = RegularBackground::new(
        Priority::P2,
        RegularBackgroundSize::Background32x32,
        TileFormat::FourBpp,
    );

    bg.fill_with(&background::GRASS_LAND);

    //sprite list
    let snake_head_v = SpriteVram::from(sprites::SNAKE_HEAD_VERTICAL.sprite(0));
    let snake_head_h = SpriteVram::from(sprites::SNAKE_HEAD_HORIZONTAL.sprite(0));
    let snake_body_straight_v = SpriteVram::from(sprites::SNAKE_BODY_STRAIGHT_VERTICAL.sprite(0));
    let snake_body_straight_h = SpriteVram::from(sprites::SNAKE_BODY_STRAIGHT_HORIZONTAL.sprite(0));
    let snake_body_turn = SpriteVram::from(sprites::SNAKE_BODY_TURN.sprite(0));
    let snake_body_end_v = SpriteVram::from(sprites::SNAKE_BODY_END_VERTICAL.sprite(0));
    let snake_body_end_h = SpriteVram::from(sprites::SNAKE_BODY_END_HORIZONTAL.sprite(0));

    //snake starting values
    let mut head_position_x = 112;
    let mut head_position_y = 64;
    let mut body_positions_x = [0; 100];
    let mut body_positions_y = [0; 100];
    body_positions_x[0] = 112;
    body_positions_x[1] = 112;
    body_positions_y[0] = 80;
    body_positions_y[1] = 96;
    let mut snake_length = 2;

    //starting movement
    let mut movement:[i32; 2] = [0, -16];
    let mut horizontal = false;

    //snake objects
    let mut snake_head = Object::new(snake_head_v.clone());
    let mut body = core::array::from_fn::<_, 130, _>(|_| Object::new(snake_body_straight_v.clone()));

    //set snake default position
    snake_head.set_pos((head_position_x, head_position_y));
    body[1].set_sprite(snake_body_end_v.clone());
    body[0].set_pos((body_positions_x[0], body_positions_y[0]));
    body[1].set_pos((body_positions_x[1], body_positions_y[1]));

    //snake body orientations
    #[derive(Copy, Clone, PartialEq)]
    enum BodySprites {
        StraightVertical,
        StraightHorizontal,
        Turn
    }


    let mut snake_body_type = core::array::from_fn::<_, 130, _>(|_| BodySprites::StraightVertical);

    let apple = SpriteVram::from(sprites::APPLE.sprite(0));
    let banana = SpriteVram::from(sprites::BANANA.sprite(0));
    let cherry = SpriteVram::from(sprites::CHERRY.sprite(0));
    let kiwi = SpriteVram::from(sprites::KIWI.sprite(0));
    let orange = SpriteVram::from(sprites::ORANGE.sprite(0));
    let lemon = SpriteVram::from(sprites::LEMON.sprite(0));



    let fruit_list = [apple, banana, cherry, kiwi, orange, lemon];

    let mut fruit_amount = 0;
    let mut fruits = core::array::from_fn::<_, 8, _>(|_| Object::new(fruit_list[0].clone()));

    let mut wait = 0;
    let mut fruit_eaten = false;
    let mut restart = false;
    let mut score = format!("{}{:03}\n\n{:03}", ChangeColour::new(6), highscore, 0 );
    let mut xinput = 0;
    let mut yinput = 0;

    loop {
        input.update();

        let score_layout = Layout::new(
            &score,
            &FONT,
            &LayoutSettings::new()
                .with_alignment(AlignmentKind::Centre)
                .with_max_group_width(16)
                .with_max_line_length(32),
        );

        let mut score_renderer = RegularBackgroundTextRenderer::new((208, 6), 0);

        //buffer input
        if input.x_tri() != Tri::Zero{
            xinput = input.x_tri() as i32;
        }
        if input.y_tri() != Tri::Zero{
            yinput = input.y_tri() as i32;
        }

        if wait == 15 { //4 times per second snake updates
            let turn; // last player input

            //determine head direction and movement
            match horizontal {
                false => {
                    turn = xinput;
                    if turn != 0 {
                        snake_body_type[0] = BodySprites::Turn;
                        horizontal = !horizontal;
                        movement = [movement[1].abs() * turn, movement[0].abs() * turn];
                        snake_head.set_sprite(snake_head_h.clone());
                        snake_head.set_hflip(turn > 0);
                        snake_head.set_vflip(!snake_head.vflip());
                    }
                    else { snake_body_type[0] = BodySprites::StraightVertical}
                },
                true => {
                    turn = yinput;
                    if turn != 0 {
                        snake_body_type[0] = BodySprites::Turn;
                        horizontal = !horizontal;
                        movement = [movement[1].abs() * turn, movement[0].abs() * turn];
                        snake_head.set_sprite(snake_head_v.clone());
                        snake_head.set_vflip(turn > 0);
                        snake_head.set_hflip(!snake_head.hflip());
                    }
                    else { snake_body_type[0] = BodySprites::StraightHorizontal}
                },
            };
            head_position_x = head_position_x + movement[0];
            head_position_y = head_position_y + movement[1];

            if head_position_x < 0 {
                head_position_x = agb::display::WIDTH - 16;
            } else if head_position_x > agb::display::WIDTH - 16 {
                head_position_x = 0;
            }
            if head_position_y < 0 {
                head_position_y = agb::display::HEIGHT - 16;
            } else if head_position_y > agb::display::HEIGHT - 16 {
                head_position_y = 0;
            }

            if fruit_eaten {
                snake_length += 1;
                snake_body_type[snake_length -1] = snake_body_type[snake_length -2];
                body[snake_length -1] = body[snake_length -2].clone();
            }

            if restart {
                if highscore < (snake_length -2) as u32 {
                    highscore = (snake_length -2) as u32;
                    let new_save_data = SaveData {
                        level : 0,
                        score: highscore,
                        inventory: [0; 20]
                    };
                    save_manager
                        .write(0, &new_save_data, &())
                        .expect("Failed to save");
                }
                snake_length = 2;
                restart = false}

            for pos in (0..snake_length).rev() {

                if pos == 0 { //first body part
                    let new_sprite;
                    match snake_body_type[pos] {
                        BodySprites::StraightVertical => {
                            new_sprite = snake_body_straight_v.clone();
                            snake_body_type[pos +1] = BodySprites::StraightVertical;
                            body[pos].set_hflip(snake_head.hflip());
                            body[pos].set_vflip(snake_head.vflip());
                        },
                        BodySprites::StraightHorizontal => {
                            new_sprite = snake_body_straight_h.clone();
                            snake_body_type[pos +1] = BodySprites::StraightHorizontal;
                            body[pos].set_hflip(snake_head.hflip());
                            body[pos].set_vflip(snake_head.vflip());
                        },
                        BodySprites::Turn => {
                            new_sprite = snake_body_turn.clone();
                            snake_body_type[pos +1] = BodySprites::Turn;
                            body[pos].set_hflip(snake_head.hflip());
                            body[pos].set_vflip(!snake_head.vflip());
                        }
                    };
                    body[pos].set_sprite(new_sprite);
                    body[pos].set_pos(snake_head.pos());
                }

                else if pos == snake_length -1 { //tail
                    let new_sprite;
                    match snake_body_type[pos] {
                        BodySprites::StraightVertical => {
                            new_sprite = snake_body_end_v.clone();
                            body[pos].set_hflip(!body[pos].hflip());
                            body[pos].set_vflip(body[pos -1].vflip());
                        },
                        BodySprites::StraightHorizontal => {
                            new_sprite = snake_body_end_h.clone();
                            body[pos].set_hflip(body[pos -1].hflip());
                            body[pos].set_vflip(!body[pos].vflip());
                        },
                        BodySprites::Turn => {
                            if pos == 1 && body[pos -1].pos().x == snake_head.pos().x{
                                new_sprite = snake_body_end_v.clone();
                                body[pos].set_hflip(!body[pos].hflip());
                                body[pos].set_vflip(!body[pos -1].vflip());
                            }
                            else if pos > 1 && body[pos -1].pos().x == body[pos -2].pos().x {
                                new_sprite = snake_body_end_v.clone();
                                body[pos].set_hflip(!body[pos].hflip());
                                body[pos].set_vflip(!body[pos -1].vflip());
                            }
                            else {
                                new_sprite = snake_body_end_h.clone();
                                body[pos].set_hflip(body[pos -1].hflip());
                                body[pos].set_vflip(!body[pos].vflip());
                            }
                            if fruit_eaten {
                                body[pos].set_vflip(!body[pos].vflip());
                            }
                        }
                    };
                    body[pos].set_sprite(new_sprite);
                    body[pos].set_pos(body[pos -1].pos());
                }

                else { //other body parts
                    let new_sprite;
                    match snake_body_type[pos] {
                        BodySprites::StraightVertical => {
                            new_sprite = snake_body_straight_v.clone();
                            snake_body_type[pos +1] = BodySprites::StraightVertical;
                        },
                        BodySprites::StraightHorizontal => {
                            new_sprite = snake_body_straight_h.clone();
                            snake_body_type[pos +1] = BodySprites::StraightHorizontal;
                        },
                        BodySprites::Turn => {
                            new_sprite = snake_body_turn.clone();
                            snake_body_type[pos +1] = BodySprites::Turn;
                        }
                    };
                    body[pos].set_sprite(new_sprite);
                    body[pos].set_pos(body[pos -1].pos());
                    body[pos].set_hflip(body[pos -1].hflip());
                    body[pos].set_vflip(body[pos -1].vflip());

                }

            }


            snake_head.set_pos((head_position_x, head_position_y));

            //fruit placement
            if fruit_amount == 0 {
                fruit_amount = rng::next_i32().rem_euclid(8);
                agb::println!("{fruit_amount}");
                for fruit in 0..fruit_amount {
                    fruits[fruit as usize].set_sprite(fruit_list[rng::next_i32().rem_euclid(5) as usize].clone());
                    let mut search_free_pos = true;
                    while search_free_pos {
                        agb::println!("still searching");
                        let xpos = rng::next_i32().rem_euclid(14) * 16;
                        let ypos = rng::next_i32().rem_euclid(9) * 16;
                        let mut free = true;
                        for pos in 0..fruit {
                            if fruits[pos as usize].pos() == vec2(xpos, ypos) {
                                free = false;
                                break;
                            }
                        }
                        if snake_head.pos() != vec2(xpos, ypos) {
                            for pos in 0..snake_length {
                                if body[pos].pos() == vec2(xpos, ypos) {
                                    free = false;
                                    break;
                                };
                            }
                            if free == true {
                                fruits[fruit as usize].set_pos(vec2(xpos, ypos));
                                search_free_pos = false;
                            }
                        }
                    }
                }

            }

            //check if snake collided
            for pos in 0..snake_length {
                if snake_head.pos() == body[pos].pos() {
                    restart = true;
                }
            }

            fruit_eaten = false;
            //check if fruit eaten
            for fruit in 0..fruit_amount {
                if snake_head.pos() == fruits[fruit as usize].pos() {
                    fruits[fruit as usize] = fruits[fruit_amount as usize -1].clone();
                    fruit_amount = fruit_amount -1;
                    if snake_length < 120 { fruit_eaten = true;}
                }
            }
            score = format!("{}{:03}\n\n{:03}", ChangeColour::new(6), highscore, snake_length -2);

            wait = 0;
            xinput = 0;
            yinput = 0;
        }
        else {
            wait += 1;
        }

        let mut frame = gfx.frame();

        mixer.frame();

        snake_head.show(&mut frame);
        for pos in 0..snake_length {
            body[pos].show(&mut frame);
        }

        for fruit in 0..fruit_amount {
            fruits[fruit as usize].show(&mut frame);
        }

        for letter in score_layout {
            score_renderer.show(&mut bg_text, &letter);
        }
        bg.show(&mut frame);
        bg_text.show(&mut frame);
        frame.commit();

        //make rng harder to predict
        let _ = rng::next_i32();
    }
}