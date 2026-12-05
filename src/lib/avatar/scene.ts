/**
 * The 3D view of the avatar. This is the only module that loads three.js, and only the drawing worker imports it.
 */

import { VRMLoaderPlugin, VRMUtils, type VRM } from '@pixiv/three-vrm'
import {
    DirectionalLight,
    Material,
    Mesh,
    PerspectiveCamera,
    Scene,
    ShaderMaterial,
    Texture,
    Vector3,
    WebGLRenderer
} from 'three'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
import { restPose, type AvatarPose } from './mapping'
import { restView, shiftView, turnView, viewDirection, zoomView } from './orbit'
import { applyShapes, eyeBoneRotation, shapeSlots } from './rig'

/** Vertical field of view in degrees: narrow, so the face is not distorted. */
const FOV = 20

/** Height and width around the face that stay in view, in metres. */
const FRAME_HEIGHT = 0.27
const FRAME_WIDTH = 0.23

/** How far below the eyes the middle of the view sits, which centres the face rather than the eyes. */
const BELOW_EYES = 0.025

/** An avatar drawn into a canvas. */
export interface AvatarScene {
    /** Fit the canvas to a size in CSS pixels. */
    resize(width: number, height: number, pixelRatio: number): void
    /** Show a pose. */
    draw(pose: AvatarPose): void
    /** Turn the view by a pointer movement on screen, in pixels. Takes effect with the next draw, like the rest. */
    turn(dx: number, dy: number): void
    /** Move the picture by a pointer movement on screen, in pixels. */
    shift(dx: number, dy: number): void
    /** Zoom by a wheel movement. */
    zoom(wheelDelta: number): void
    /** Look at the face from straight ahead again. */
    resetView(): void
    /** Free the model and the graphics context. The canvas cannot be drawn into again. */
    dispose(): void
}

async function loadVrm(model: ArrayBuffer): Promise<VRM> {
    const loader = new GLTFLoader()
    loader.register(parser => new VRMLoaderPlugin(parser))

    const gltf = await loader.parseAsync(model, '')
    const vrm = gltf.userData.vrm as VRM | undefined
    if (!vrm) throw new Error('not a VRM model')

    // The face's parts share one vertex list, and each would get its own copy of every shape key over all of it
    VRMUtils.removeUnnecessaryVertices(gltf.scene)

    return vrm
}

/** Give the graphics process room for the page's own frames before going on. */
const breathe = () => new Promise<void>(resolve => setTimeout(resolve))

/**
 * Hand the model to the graphics card in small steps. The page shares the card's process, so one large upload would hold
 * up its frames even from a worker.
 */
async function warmUp(renderer: WebGLRenderer, scene: Scene, camera: PerspectiveCamera, meshes: Mesh[]): Promise<void> {
    await renderer.compileAsync(scene, camera)

    const textures = new Set<Texture>()
    for (const mesh of meshes) {
        for (const material of ([] as Material[]).concat(mesh.material)) {
            for (const uniform of Object.values((material as ShaderMaterial).uniforms ?? {})) {
                if (uniform.value instanceof Texture) textures.add(uniform.value)
            }
        }
    }

    for (const texture of textures) {
        renderer.initTexture(texture)
        await breathe()
    }

    // Geometry and shape keys go up when a mesh is first drawn, so draw them one at a time
    const culled = meshes.map(mesh => mesh.frustumCulled)
    for (const mesh of meshes) mesh.visible = false

    for (const [index, mesh] of meshes.entries()) {
        mesh.visible = true
        mesh.frustumCulled = false
        renderer.render(scene, camera)
        mesh.visible = false
        mesh.frustumCulled = culled[index]
        await breathe()
    }

    for (const mesh of meshes) mesh.visible = true
}

/**
 * Load the avatar and prepare to draw it.
 *
 * @param canvas Where to draw. The picture is not mirrored.
 * @param model The contents of a VRM 0.x file.
 */
export async function createAvatarScene(canvas: OffscreenCanvas, model: ArrayBuffer): Promise<AvatarScene> {
    const vrm = await loadVrm(model)

    // A VRM 0.x model faces away from the default camera
    VRMUtils.rotateVRM0(vrm)

    let renderer: WebGLRenderer
    try {
        renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true })
    } catch (error) {
        VRMUtils.deepDispose(vrm.scene)
        throw error
    }

    const scene = new Scene()
    scene.add(vrm.scene)
    scene.updateMatrixWorld(true)

    const meshes: Mesh[] = []
    vrm.scene.traverse(object => {
        if (object instanceof Mesh) meshes.push(object)
    })
    const slots = shapeSlots(meshes)

    const eyes = (['left', 'right'] as const).map(side => ({ side, bone: vrm.humanoid.getNormalizedBoneNode(`${side}Eye`) }))

    // The camera looks straight at the face, from between the eyes
    const middle = new Vector3()
    const left = vrm.humanoid.getRawBoneNode('leftEye')
    const right = vrm.humanoid.getRawBoneNode('rightEye')
    const head = vrm.humanoid.getRawBoneNode('head')
    if (left && right) {
        middle.copy(left.getWorldPosition(new Vector3())).add(right.getWorldPosition(new Vector3())).multiplyScalar(0.5)
    } else {
        head?.getWorldPosition(middle)
    }
    middle.y -= BELOW_EYES

    const camera = new PerspectiveCamera(FOV, 1, 0.05, 10)

    // The model's materials are shaded ones, black without light. The light comes with the camera, so every side the
    // view turns to is lit; at this strength a surface facing it shows its drawn colour.
    const light = new DirectionalLight(0xffffff, Math.PI)
    scene.add(light, light.target)

    const view = restView()
    let distance = 1
    let heightPx = 1

    function placeCamera() {
        const target = new Vector3(...view.offset).add(middle)
        camera.position
            .set(...viewDirection(view))
            .multiplyScalar(distance * view.zoom)
            .add(target)
        camera.lookAt(target)
        light.position.copy(camera.position)
        light.target.position.copy(target)
    }

    function release() {
        VRMUtils.deepDispose(vrm.scene)
        renderer.dispose()
        renderer.forceContextLoss()
    }

    try {
        placeCamera()
        await warmUp(renderer, scene, camera, meshes)
    } catch (error) {
        release()
        throw error
    }

    function draw(pose: AvatarPose) {
        for (const { side, bone } of eyes) {
            const { x, y } = eyeBoneRotation(pose[side])
            bone?.rotation.set(x, y, 0, 'YXZ')
        }

        // Only the humanoid is updated: `vrm.update` would let the model's own gaze and expressions write over the pose
        vrm.humanoid.update()

        applyShapes(slots, pose.shapes)
        placeCamera()
        renderer.render(scene, camera)
    }

    draw(restPose())

    return {
        resize(width, height, pixelRatio) {
            if (width <= 0 || height <= 0) return

            renderer.setPixelRatio(pixelRatio)
            renderer.setSize(width, height, false)

            camera.aspect = width / height
            const span = Math.max(FRAME_HEIGHT, FRAME_WIDTH / camera.aspect)
            distance = span / (2 * Math.tan((FOV * Math.PI) / 360))
            heightPx = height
            camera.updateProjectionMatrix()
        },

        draw,

        turn(dx, dy) {
            turnView(view, dx, dy)
        },

        shift(dx, dy) {
            const metresPerPixel = (2 * distance * view.zoom * Math.tan((FOV * Math.PI) / 360)) / heightPx
            shiftView(view, dx, dy, metresPerPixel)
        },

        zoom(wheelDelta) {
            zoomView(view, wheelDelta)
        },

        resetView() {
            Object.assign(view, restView())
        },

        dispose: release
    }
}
